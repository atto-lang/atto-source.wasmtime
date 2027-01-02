"""Development conformance driver for trusted local RS-built modules only.
Uses Wasmtime's Python bindings, separate from the sealed production host.
"""

from contextlib import redirect_stdout
from io import StringIO
import sys
import wasmtime as wt

engine = wt.Engine()
module = wt.Module.from_file(engine, sys.argv[1])
# Trusted test bytes only. Never deserialize an artifact read from the CLI.
if sys.argv[2:] == ["--recover-aot"]:
    compiled = module.serialize()
    module.close()
    module = wt.Module.deserialize(engine, compiled)
workers = []
pending = []
linked = sys.argv[2:] == ["--supervised"]
recover = sys.argv[2:] in (["--recover"], ["--recover-aot"])
limit = 1 if recover else 16 if sys.argv[2:] == ["--restart=16"] or linked else 0
owner = None
first_child = 0


def checkpoint(exports, kind):
    cell = exports.get(f"atto_checkpoint_v1_{kind}")
    if not isinstance(cell, wt.Global):
        raise ValueError("missing actor checkpoint")
    return cell


def start(kind, inputs):
    store, exports = instance(True)
    try:
        exports["actor_init"](store, kind, *inputs)
    except BaseException as error:
        overflow = (
            isinstance(error, wt.Trap) and exports["panic_code"].value(store) == 1
        )
        store.close()
        if overflow:
            raise ValueError("integer overflow") from error
        raise
    return store, exports, kind, inputs if limit else ()


def instance(child):
    store = wt.Store(engine)

    def spawn(kind, *inputs):
        if (child and (store is not owner or not inputs)) or len(workers) >= 16 or len(inputs) > 256:
            raise ValueError("invalid spawn")
        workers.append(start(kind, inputs))
        return len(workers) - 1

    def send(ref, n):
        if (child and (store is not owner or ref < first_child)) or not 0 <= ref < len(workers) or len(pending) >= 128:
            raise ValueError("invalid mail")
        pending.append((ref, n))

    def write(caller, ptr, length):
        memory = caller.get("memory")
        if ptr < 0 or length < 0 or ptr + length > memory.data_len(caller):
            raise ValueError("invalid buffer")
        sys.stdout.write(memory.read(caller, ptr, ptr + length).decode())

    host = {
        "actor_spawn": spawn,
        "actor_spawn_init": spawn,
        "actor_send": send,
        "print_i64": lambda n: print(n, end=""),
        "print_newline": lambda: print(),
        "print_str": write,
    }
    imports = []
    for item in module.imports:
        if item.module != "atto" or item.name not in host:
            raise ValueError("unknown host import")
        imports.append(
            wt.Func(
                store,
                item.type,
                host[item.name],
                access_caller=item.name == "print_str",
            )
        )
    return store, wt.Instance(store, module, imports).exports(store)


def run():
    global owner, first_child
    root, entry = instance(False)
    try:
        entry["main"](root)
        if linked:
            if len(workers) != 1 or pending:
                raise ValueError("expected a linked child")
            turns = ((0, int(line)) for line in sys.stdin)
        else:
            if not workers:
                raise ValueError("unexpected turn order")
            turns = pending
        seq = [0] * 16
        restarts = [0] * 16
        for ref, n in turns:
            store, exports, kind, inputs = workers[ref]
            if not -(2**63) <= n < 2**63:
                raise ValueError("invalid i64")
            owner = store
            first_child = len(workers)
            queued = len(pending)
            committed = checkpoint(exports, kind).value(store) if inputs and limit and not linked else None
            try:
                # A trapped receive cannot publish output, including output
                # produced by a tentative child during this turn.
                with redirect_stdout(StringIO()) as staged:
                    exports["actor_receive"](store, kind, n, seq[ref])
                sys.stdout.write(staged.getvalue())
                seq[ref] += 1
            except wt.Trap:
                if (
                    not linked
                    and exports["panic_code"].value(store) == 1
                    and restarts[ref] >= limit
                ):
                    raise ValueError("integer overflow")
                if not linked and not inputs:
                    raise
                if exports["panic_code"].value(store) != (2 if linked else 1):
                    raise
                if restarts[ref] >= limit:
                    if linked:
                        raise ValueError("E_RESTART_LIMIT")
                    raise
                # A trapped turn cannot publish child refs or mail. Restore
                # one scalar only, after initialization in a private store.
                del pending[queued:]
                while len(workers) > first_child:
                    workers.pop()[0].close()
                owner = None
                workers[ref] = start(kind, inputs)
                store.close()
                if committed is not None:
                    replacement, fresh, *_ = workers[ref]
                    checkpoint(fresh, kind).set_value(replacement, committed)
                restarts[ref] += 1
                if restarts[ref] == limit:
                    workers[ref] = (*workers[ref][:3], ())
                seq[ref] = 0
        if limit and not linked and sum(restarts) != limit:
            raise ValueError("unexpected replay count")
    finally:
        owner = None
        for store, *_ in workers:
            store.close()
        workers.clear()
        pending.clear()
        root.close()


run()
