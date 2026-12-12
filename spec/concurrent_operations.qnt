// 入荷・取り置き・確定・取り消しが同時に走るモデル。
// 実装は各操作で在庫を読み、ドメインで計算した在庫数をそのまま書き戻す。
// 読んでから書くまでに他の操作が割り込むと、先に書かれた更新を上書きして失う
module concurrentOperations {
    type Op = Restock | Reserve | Confirm | Cancel

    // 購入者ごとの取り置き。実装では取り置きは行ごとに保存されるので、在庫数のように上書きで失われることはない
    type Reservation = None | Reserved | Confirmed | Cancelled | Rejected

    type Snapshot = { stock: int, available: int }

    type Session = Idle | Running({ op: Op, seen: Snapshot })

    type Lock = Free | HeldBy(str)

    pure val ADMIN = "admin"
    pure val BUYERS = Set("X", "Y")
    pure val CLIENTS = BUYERS.union(Set(ADMIN))

    var stock: int
    var reservations: str -> Reservation
    var sessions: str -> Session
    var lock: Lock

    // 検査専用。実際に起きた入荷と確定の回数を、上書きの影響を受けずに数える
    var restocked: int
    var shipped: int

    def available: int = stock - BUYERS.filter(b => reservations.get(b) == Reserved).size()

    pure def opOf(s: Session): Op = match s {
        | Running(r) => r.op
        | Idle => Restock
    }

    pure def seenOf(s: Session): Snapshot = match s {
        | Running(r) => r.seen
        | Idle => { stock: 0, available: 0 }
    }

    // その利用者が今始められる操作
    def canStart(c: str, op: Op): bool =
        if (c == ADMIN) op == Restock
        else match reservations.get(c) {
            | None => op == Reserve
            | Reserved => op == Confirm or op == Cancel
            | _ => false
        }

    action init = all {
        stock' = 1,
        reservations' = BUYERS.mapBy(b => None),
        sessions' = CLIENTS.mapBy(c => Idle),
        lock' = Free,
        restocked' = 1,
        shipped' = 0,
    }

    action begin(c: str, op: Op): bool = all {
        sessions.get(c) == Idle,
        canStart(c, op),
        lock == Free,
        sessions' = sessions.set(c, Running({ op: op, seen: { stock: stock, available: available } })),
        stock' = stock,
        reservations' = reservations,
        lock' = HeldBy(c),
        restocked' = restocked,
        shipped' = shipped,
    }

    action commit(c: str): bool = all {
        sessions.get(c) != Idle,
        sessions' = sessions.set(c, Idle),
        lock' = Free,
        val op = opOf(sessions.get(c))
        val seen = seenOf(sessions.get(c))
        if (op == Restock) all {
            stock' = seen.stock + 1,
            reservations' = reservations,
            restocked' = restocked + 1,
            shipped' = shipped,
        } else if (op == Reserve) all {
            stock' = stock,
            reservations' = reservations.set(c, if (seen.available >= 1) Reserved else Rejected),
            restocked' = restocked,
            shipped' = shipped,
        } else if (op == Confirm) all {
            stock' = seen.stock - 1,
            reservations' = reservations.set(c, Confirmed),
            restocked' = restocked,
            shipped' = shipped + 1,
        } else all {
            stock' = stock,
            reservations' = reservations.set(c, Cancelled),
            restocked' = restocked,
            shipped' = shipped,
        },
    }

    action step = {
        nondet c = CLIENTS.oneOf()
        nondet op = Set(Restock, Reserve, Confirm, Cancel).oneOf()
        any { begin(c, op), commit(c) }
    }
}

module concurrentOperationsTest {
    import concurrentOperations.*

    // 入荷した数は、在庫に残っているか出荷されたかのどちらか
    val noLostUpdate = restocked == stock + shipped
    val noOversell = available >= 0
    val invariants = noLostUpdate and noOversell
}
