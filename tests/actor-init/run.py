"""Development conformance driver for trusted local RS-built modules only.
Uses Wasmtime's Python bindings, separate from the sealed production host.
"""

import sys
import wasmtime as wt

engine = wt.Engine()
module = wt.Module.from_file(engine, sys.argv[1])
workers = []
pending = []


def instance(child):
    store = wt.Store(engine)

    def spawn(kind, *inputs):
        if child or len(workers) >= 16 or len(inputs) > 32:
            raise ValueError("invalid spawn")
        worker = instance(True)
        worker[1]["actor_init"](worker[0], kind, *inputs)
        workers.append((*worker, kind))
        return len(workers) - 1

    def send(ref, n):
        if child or not 0 <= ref < len(workers) or len(pending) >= 16:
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
    root, entry = instance(False)
    entry["main"](root)
    if sys.argv[2:] == ["--supervised"]:
        if len(workers) != 1 or pending:
            raise ValueError("expected a linked child")
        seq = 0
        for line in sys.stdin:
            store, exports, kind = workers[0]
            n = int(line)
            if not -(2**63) <= n < 2**63:
                raise ValueError("invalid i64")
            try:
                exports["actor_receive"](store, kind, n, seq)
                seq += 1
            except wt.Trap:
                if exports["panic_code"].value(store) != 2:
                    raise
                replacement, code = instance(True)
                code["actor_init"](replacement, kind)
                workers[0] = replacement, code, kind
                seq = 0
    else:
        if len(pending) != len(workers) or not workers:
            raise ValueError("expected one turn per child")
        for i, (ref, n) in enumerate(pending):
            if i != ref:
                raise ValueError("unexpected turn order")
            store, exports, kind = workers[ref]
            exports["actor_receive"](store, kind, n, 0)


run()
