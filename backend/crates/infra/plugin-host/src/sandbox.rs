//! Sandboxed WASI execution of extension modules.

use std::any::Any;
use std::collections::BTreeMap;
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::sync::Arc;

use wasmtime::{
    Caller, Config, Engine, Error, Instance, Linker, Module, Store, StoreLimits,
    StoreLimitsBuilder, TypedFunc,
};
use wasmtime_wasi::p1::{self, WasiP1Ctx};
use wasmtime_wasi::p2::pipe::MemoryOutputPipe;
use wasmtime_wasi::{FsPerms, I32Exit, WasiCtxBuilder};

use crate::error::ExtensionError;
use crate::limits::HostLimits;
use crate::manifest::{Capabilities, ExtensionId, setting_env_key};
use crate::ports::ExtensionHttpClient;

/// Host module exposing capability-checked functions to guests.
const HOST_MODULE: &str = "leaf:host";

/// One sandboxed execution request.
pub(crate) struct ExecutionInput<'a> {
    /// WebAssembly module bytes or WAT text.
    pub module_bytes: &'a [u8],
    /// Identifier of the extension being executed.
    pub extension_id: &'a ExtensionId,
    /// Capabilities declared by the manifest.
    pub capabilities: &'a Capabilities,
    /// Host storage directory preopened at `/storage` when storage is granted.
    pub storage_dir: Option<&'a Path>,
    /// Effective settings exposed as environment variables.
    pub settings: &'a BTreeMap<String, String>,
    /// Extra environment variables describing the invocation.
    pub extra_env: &'a [(String, String)],
    /// Bridge used by allowlisted HTTP requests.
    pub http_client: Arc<dyn ExtensionHttpClient>,
    /// Whether detailed diagnostics should be attached to errors.
    pub development_mode: bool,
}

/// Captured output of one successful execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionOutput {
    /// Captured standard output.
    pub stdout: String,
    /// Captured standard error.
    pub stderr: String,
}

/// Reusable WASI engine with per-execution fuel and memory limits.
pub(crate) struct Sandbox {
    engine: Engine,
    limits: HostLimits,
}

struct StoreState {
    wasi: WasiP1Ctx,
    capabilities: Capabilities,
    http_client: Arc<dyn ExtensionHttpClient>,
    limits: StoreLimits,
}

impl Sandbox {
    /// Create the engine and validate its configuration.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::Runtime`] when the engine cannot be built.
    pub(crate) fn new(limits: HostLimits) -> Result<Self, ExtensionError> {
        let mut config = Config::new();
        config.consume_fuel(true);
        let engine = Engine::new(&config).map_err(|error| {
            ExtensionError::Runtime(format!("cannot build WASI engine: {error}"))
        })?;
        Ok(Self { engine, limits })
    }

    /// Execute one module, containing traps and panics as errors.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::Runtime`] when the module fails to compile,
    /// cannot be instantiated, traps, panics, exceeds its limits, or exits
    /// with a non-zero status.
    pub(crate) fn execute(
        &self,
        input: &ExecutionInput<'_>,
    ) -> Result<ExecutionOutput, ExtensionError> {
        match panic::catch_unwind(AssertUnwindSafe(|| self.execute_inner(input))) {
            Ok(result) => result,
            Err(payload) => Err(ExtensionError::Runtime(format!(
                "extension panicked: {}",
                panic_message(payload.as_ref())
            ))),
        }
    }

    fn execute_inner(&self, input: &ExecutionInput<'_>) -> Result<ExecutionOutput, ExtensionError> {
        let module = Module::new(&self.engine, input.module_bytes)
            .map_err(|error| ExtensionError::Runtime(format!("compile module: {error}")))?;
        let stdout_pipe = MemoryOutputPipe::new(self.limits.max_stdout_bytes);
        let stderr_pipe = MemoryOutputPipe::new(self.limits.max_stdout_bytes);
        let mut store = self.build_store(input, stdout_pipe.clone(), stderr_pipe.clone())?;
        let linker = self.build_linker()?;
        let instance = linker
            .instantiate(&mut store, &module)
            .map_err(|error| ExtensionError::Runtime(format!("instantiate module: {error}")))?;
        let entry = entry_function(&instance, &mut store)?;

        let result = entry.call(&mut store, ());
        let stdout = String::from_utf8_lossy(&stdout_pipe.contents()).into_owned();
        let stderr = String::from_utf8_lossy(&stderr_pipe.contents()).into_owned();
        finish(result, stdout, stderr, input.development_mode)
    }

    fn build_store(
        &self,
        input: &ExecutionInput<'_>,
        stdout: MemoryOutputPipe,
        stderr: MemoryOutputPipe,
    ) -> Result<Store<StoreState>, ExtensionError> {
        let mut builder = WasiCtxBuilder::new();
        builder
            .stdout(stdout)
            .stderr(stderr)
            .args(&[input.extension_id.as_str()])
            .allow_tcp(false)
            .allow_udp(false)
            .allow_ip_name_lookup(false);

        let mut env = vec![(
            String::from("LEAF_EXTENSION_ID"),
            input.extension_id.to_string(),
        )];
        if input.capabilities.storage {
            env.push((String::from("LEAF_STORAGE_DIR"), String::from("/storage")));
        }
        for (key, value) in input.settings {
            env.push((setting_env_key(key), value.clone()));
        }
        env.extend(input.extra_env.iter().cloned());
        builder.envs(&env);

        if input.capabilities.storage {
            let storage = input.storage_dir.ok_or_else(|| {
                ExtensionError::Runtime(
                    "storage capability granted without a storage directory".into(),
                )
            })?;
            builder
                .preopened_dir(storage, "/storage", FsPerms::ReadWrite)
                .map_err(|error| {
                    ExtensionError::Runtime(format!(
                        "preopen storage `{}`: {error}",
                        storage.display()
                    ))
                })?;
        }

        let limits = StoreLimitsBuilder::new()
            .memory_size(self.limits.max_memory_bytes)
            .build();
        let state = StoreState {
            wasi: builder.build_p1(),
            capabilities: input.capabilities.clone(),
            http_client: input.http_client.clone(),
            limits,
        };
        let mut store = Store::new(&self.engine, state);
        store
            .set_fuel(self.limits.fuel)
            .map_err(|error| ExtensionError::Runtime(format!("configure fuel: {error}")))?;
        store.limiter(|state| &mut state.limits);
        Ok(store)
    }

    fn build_linker(&self) -> Result<Linker<StoreState>, ExtensionError> {
        let mut linker: Linker<StoreState> = Linker::new(&self.engine);
        p1::add_to_linker_sync(&mut linker, |state| &mut state.wasi)
            .map_err(|error| ExtensionError::Runtime(format!("link WASI: {error}")))?;
        linker
            .func_wrap(HOST_MODULE, "http_request", http_request)
            .map_err(|error| ExtensionError::Runtime(format!("link http bridge: {error}")))?;
        linker
            .func_wrap(HOST_MODULE, "read_secret", read_secret)
            .map_err(|error| ExtensionError::Runtime(format!("link secret guard: {error}")))?;
        Ok(linker)
    }
}

fn http_request(
    mut caller: Caller<'_, StoreState>,
    host_ptr: i32,
    host_len: i32,
    path_ptr: i32,
    path_len: i32,
) -> Result<i32, Error> {
    let host = read_guest_string(&mut caller, host_ptr, host_len)?;
    let path = read_guest_string(&mut caller, path_ptr, path_len)?;
    let state = caller.data();
    if !state.capabilities.allows_http(&host) {
        return Err(Error::msg(format!(
            "network capability not declared for host `{host}`"
        )));
    }
    state
        .http_client
        .request(&host, &path)
        .map_err(|error| Error::msg(error.to_string()))?;
    Ok(0)
}

fn read_secret(
    mut caller: Caller<'_, StoreState>,
    name_ptr: i32,
    name_len: i32,
) -> Result<i32, Error> {
    let _ = read_guest_string(&mut caller, name_ptr, name_len);
    Err(Error::msg(
        "access denied: extensions cannot read panel secrets",
    ))
}

fn entry_function(
    instance: &Instance,
    store: &mut Store<StoreState>,
) -> Result<TypedFunc<(), ()>, ExtensionError> {
    let entry = instance
        .get_func(&mut *store, "_start")
        .or_else(|| instance.get_func(&mut *store, "run"))
        .ok_or_else(|| {
            ExtensionError::Runtime("module does not export `_start` or `run`".into())
        })?;
    entry
        .typed::<(), ()>(&*store)
        .map_err(|error| ExtensionError::Runtime(format!("entry signature: {error}")))
}

fn finish(
    result: Result<(), Error>,
    stdout: String,
    stderr: String,
    development_mode: bool,
) -> Result<ExecutionOutput, ExtensionError> {
    match result {
        Ok(()) => Ok(ExecutionOutput { stdout, stderr }),
        Err(error) => {
            let message = if let Some(exit) = error.downcast_ref::<I32Exit>() {
                if exit.0 == 0 {
                    return Ok(ExecutionOutput { stdout, stderr });
                }
                format!("extension exited with status {}", exit.0)
            } else {
                format!("{error:#}")
            };
            let message = if development_mode && !stderr.is_empty() {
                format!("{message}; stderr: {stderr}")
            } else {
                message
            };
            Err(ExtensionError::Runtime(message))
        }
    }
}

fn read_guest_string(
    caller: &mut Caller<'_, StoreState>,
    pointer: i32,
    length: i32,
) -> Result<String, Error> {
    let pointer = usize::try_from(pointer).map_err(|_| Error::msg("negative guest pointer"))?;
    let length = usize::try_from(length).map_err(|_| Error::msg("negative guest length"))?;
    let memory = caller
        .get_export("memory")
        .and_then(wasmtime::Extern::into_memory)
        .ok_or_else(|| Error::msg("guest does not export memory"))?;
    let end = pointer
        .checked_add(length)
        .ok_or_else(|| Error::msg("guest string range overflow"))?;
    let bytes = memory
        .data(&*caller)
        .get(pointer..end)
        .ok_or_else(|| Error::msg("guest string is out of bounds"))?;
    String::from_utf8(bytes.to_vec()).map_err(|_| Error::msg("guest string is not UTF-8"))
}

fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown panic".into()
    }
}
