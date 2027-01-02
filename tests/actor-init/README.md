# Experimental integer actor initialization

## Backend integration

The development Wasmtime driver accepts typed startup values from RS and constructs separate stores for sibling workers. Both the WAT smoke case and the RS-generated artifact passed locally. Production sealed AOT support is still open.

Run from the checkout root.

```sh
python3 tests/actor-init/test_startup.py
```

## Recovery test

Run the pinned RS comparison from atto-platform-conformance. The driver uses
Wasmtime 51 and one Store per child. With `--recover` it replays the original
inputs into a fresh store, restores one committed i64 and drops output, mail and
children from a trapped receive. The older `--supervised` driver remains a
separate compatibility check.

With `--recover-aot` the process serializes its own local module and loads the
result back into the same engine. This test never accepts native code from a
file or external service. The Rust sealed loader has its own admission contract
and remains unchanged.
