# Tasks

## 1. Kernel

- [x] 1.1 Add typed ids (`UserId`, `NodeId`, `ServerId`) and `DomainError` variants, and verify unit tests cover id generation and error display
- [x] 1.2 Add the `Clock` port with a real implementation and a `FixedClock` test double, and verify the fixed clock returns the value it was built with

## 2. Users

- [x] 2.1 Add `User`, `Email`, and `PasswordHash` value objects, and verify the tests for valid and malformed email pass
- [x] 2.2 Add the `UserRepository` port and `InMemoryUserRepository` behind `fakes`, and verify the repository contract suite passes against the fake

## 3. Nodes

- [x] 3.1 Add `Node` and `NodeStatus`, including last-seen stamping and optional certificate fingerprint, and verify the tests for status validation and liveness updates pass
- [x] 3.2 Add the `NodeRepository` and `NodeGateway` ports with fakes, and verify both contract suites pass against the fakes

## 4. Servers

- [ ] 4.1 Add `Server`, `ServerSpec` (builder), and `ServerStatus`, and verify the tests for spec validation pass
- [ ] 4.2 Implement the state machine methods with `DomainError::Conflict` on invalid transitions, and verify the tests for every valid and invalid transition pass
- [ ] 4.3 Add the `ServerRepository` and `JobQueue` ports with fakes, and verify both contract suites pass against the fakes

## 5. Verification

- [ ] 5.1 Run `just test` and verify it is green across the workspace
