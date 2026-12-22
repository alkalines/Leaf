//! The panel/node action contract: the request and response envelope, the
//! error model, and one typed request and response per action.
//!
//! The crate is transport-free and carries no gRPC dependency, so both the node
//! agent's HTTP server and the panel's action client decode the same shapes.

pub mod backups;
mod bytes;
pub mod envelope;
pub mod files;
pub mod firewall;
pub mod instance;
pub mod lifecycle;
pub mod media;
pub mod node;
pub mod operation;
pub mod status;
pub mod storage;
pub mod ticket;

pub use backups::{
    BackupArchive, BackupStatus, BackupStore, CreateBackupRequest, DeleteBackupRequest,
    DownloadBackupRequest, DownloadBackupResponse, ExportInstanceRequest, ImportInstanceRequest,
    RestoreBackupRequest,
};
pub use envelope::{ActionError, ActionRequest, ActionResponse, EnvelopeError, ErrorCode};
pub use files::{
    ChmodFileRequest, CompressFilesRequest, CopyFileRequest, CreateDirectoryRequest,
    DecompressFileRequest, DecompressFileResponse, DeleteFilesRequest, DeleteFilesResponse,
    DownloadFileRequest, DownloadFileResponse, FileEntry, FileEntryResponse, FileKind,
    ListFilesRequest, ListFilesResponse, PullFileRequest, ReadFileRequest, ReadFileResponse,
    RenameFileRequest, SearchFilesRequest, SearchFilesResponse, UploadFileRequest,
    UploadFileResponse, WriteFileRequest,
};
pub use firewall::{
    AddDynamicMappingRequest, AddDynamicMappingResponse, ApplyFirewallRequest,
    ApplySpeedCapsRequest, BandwidthUsage, ConfigureVpcSubnetRequest, ConfigureVpcTunnelRequest,
    DynamicPortMapping, FirewallRuleSpec, GetInstanceFirewallRequest, InstanceFirewallState,
    PublicPort, RebuildDhcpRequest, RemoveDynamicMappingRequest, RemoveFirewallRequest,
};
pub use instance::{
    CreateInstanceRequest, DeleteInstanceRequest, GetInstanceStateRequest, InstanceKind,
    InstanceSpec, InstanceState, InstanceStateResponse, InstanceStats, PowerAction,
    PowerInstanceRequest,
};
pub use lifecycle::{
    AttachPassthroughDeviceRequest, CancelTransferRequest, CloneRequest,
    DetachPassthroughDeviceRequest, DisableRescueRequest, ExecInstanceRequest,
    ExecInstanceResponse, GetInstallLogsRequest, GetInstallLogsResponse, InstanceAllocation,
    InstanceConfiguration, InstanceMount, ListVncKeymapsResponse, MigrateDiskRequest,
    MigrateRequest, OpenVncRequest, PassthroughDeviceInfo, RebuildRequest, RescueRequest,
    ResizeRequest, RunInstallScriptRequest, SetHostnameRequest, SetInstanceSuspendedRequest,
    SetRootPasswordRequest, SetVncPasswordRequest, UpdateInstanceConfigRequest, VncSessionResponse,
};
pub use media::{
    AttachIsoRequest, CreateTemplateRequest, DeleteMediaRequest, DownloadMediaRequest,
    ListMediaRequest, ListMediaResponse, MediaEntry, MediaKind, OsImage,
};
pub use node::{
    ActivityRecord, AddressList, DataEndpoint, DataRoots, DataTlsMode, DrainActivityResponse,
    IncusConfig, IncusNetworkConfig, IncusPoolConfig, IncusProfileConfig, LocationKind,
    LocationPurpose, NodeConfig, NodeDiagnostics, NodeInfo, NodeStats, NodeSystemInfo, Placement,
    RelayPolicy, StorageLocation, StoragePoolUsage, WingsConfig,
};
pub use operation::{Operation, OperationHandle, OperationOutcome, OperationStep};
pub use status::{
    FirewallStatus, InstanceSnapshot, LocationSnapshot, NodeReadings, PoolSnapshot, ServiceHealth,
    StatusSnapshot,
};
pub use storage::{
    CreatePoolRequest, CreateVolumeRequest, DeletePoolRequest, DeleteVolumeRequest,
    DiskResizeResult, GetPoolConfigRequest, ListPoolsResponse, OrphanedDiskInfo, PoolConfig,
    PoolInfo, PoolSource, RaidArrayInfo, RemoveOrphanedDiskRequest, SmartDiskInfo,
    UpdatePoolRequest, VolumeInfo, VolumeResponse,
};
pub use ticket::{
    ConsoleTicketRequest, DataPortAction, DataPortTicket, FileTicketAction, FileTicketRequest,
};
