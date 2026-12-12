module concurrency {
    type ClientState =
        | Idle
        | Read(int)
        | Done(bool)

    type Lock =
        | Free
        | HeldBy(str)

    var stock: int
    var reserved: int
    var lock: Lock
    var clients: str -> ClientState

    def available: int = stock - reserved

    pure val CLIENTS = Set("X", "Y")

    pure def isRead(s: ClientState): bool = match s {
        | Read(_) => true
        | _ => false
    }

    pure def seenOf(s: ClientState): int = match s {
        | Read(n) => n
        | _ => 0
    }

    action init = all {
        stock' = 1,
        reserved' = 0,
        lock' = Free,
        clients' = CLIENTS.mapBy(c => Idle),
    }

    action read(c: str): bool = all {
        stock' = stock,
        reserved' = reserved,

        clients.get(c) == Idle,
        lock == Free,
        lock' = HeldBy(c),
        clients' = clients.set(c, Read(available)),
    }

    action write(c: str): bool = all {
        isRead(clients.get(c)),
        lock' = Free,

        stock' = stock,

        if (seenOf(clients.get(c)) >= 1) all {
            reserved' = reserved + 1,
            clients' = clients.set(c, Done(true)),
        } else all {
            reserved' = reserved,
            clients' = clients.set(c, Done(false)),
        },
    }

    action step = {
        nondet c = CLIENTS.oneOf()
        any {
            read(c),
            write(c),
        }
    }
}

module concurrencyTest {
    import concurrency.*

    val noOversell = available >= 0
}
