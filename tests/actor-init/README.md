# Experimental integer actor initialization

## Backend integration

The development Wasmtime driver accepts typed startup values from RS and constructs separate stores for sibling workers. Both the WAT smoke case and the RS-generated artifact passed locally. Production sealed AOT support is still open.

Run from the checkout root.

```sh
python3 tests/actor-init/test_startup.py
```

## Initial experimental runner

The Python development driver uses Wasmtime 51 and a separate store per worker. This does not exercise the production sealed AOT host.

Use only trusted, locally generated modules from the RS actor init profile. Run the parity suite with `--targets rs` to exercise both hosts on the same artifact. Pass `--supervised` only for the linked counter with one signed decimal mail per line.

See [the proposed contract](https://github.com/atto-lang/atto-spec/pull/1181) and [shared cases](https://github.com/atto-lang/atto-spec/pull/1182). The matching branch in atto-lang/atto-compilers-parity-testing is `feature/actor-init-int-v1`. Run `python3 actor-init/verify.py --targets rs` from that checkout with sibling repositories. The runner checks shared files for drift.
