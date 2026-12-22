# Tasks

## 1. Dev profile images

- [x] 1.1 Add the `BUILD_PROFILE` argument (default `dev`) to `docker/images.Dockerfile`, build with `--profile "$BUILD_PROFILE"`, and copy the binaries from the matching target directory; rebuild the panel and node images and verify the stack comes back with the API healthy and `node-1` online.
- [x] 1.2 Verify that a backend source edit rebuilds the panel image incrementally, timing the rebuild.

## 2. Docs

- [x] 2.1 Record the Cranelift dev profile rule in `AGENTS.md` and the image profile in `docs/agents/environment.md`; run `openspec validate --all --strict`.
