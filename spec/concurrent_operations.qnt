// 入荷・取り置き・確定・取り消しが同時に走るモデル。
// 実装は各操作で在庫を読み、ドメインで計算した在庫数をそのまま書き戻す。
// 読んでから書くまでに他の操作が割り込むと、先に書かれた更新を上書きして失う
module concurrentOperations {
    // ロックなしの版も検査用モジュールとして残し、「ロックがないと壊れる」ことも CI で確かめる。
    // ロックなしでも壊れないモデルになったら、ロックありの検査は何も示していないことになる
    const USE_LOCK: bool

    type Op = Restock | Reserve | Confirm | Cancel

    // 購入者ごとの取り置き。実装では取り置きは行ごとに保存されるので、ロックがあれば在庫数のように上書きで失われることはない
    type Reservation = None | Reserved | Confirmed | Cancelled | Rejected

    type Snapshot = { stock: int, available: int }

    type Session = Idle | Running({ op: Op, seen: Snapshot })

    type Lock = Free | HeldBy(str)

    pure val ADMIN = "admin"
    pure val BUYERS = Set("X", "Y")
    // X は 2 つの操作を同時に走らせられる。同じ取り置きへの確定が重なる場合を探索に含めるため
    pure val SESSIONS = Set(ADMIN, "X1", "X2", "Y")

    pure def buyerOf(s: str): str = if (s == "X1" or s == "X2") "X" else s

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

    // その操作が今始められるか。始めた時点の取り置きの状態だけで決まり、書くときには確かめ直さない
    def canStart(s: str, op: Op): bool =
        if (s == ADMIN) op == Restock
        else match reservations.get(buyerOf(s)) {
            | None => op == Reserve
            | Reserved => op == Confirm or op == Cancel
            | _ => false
        }

    action init = all {
        stock' = 1,
        reservations' = BUYERS.mapBy(b => None),
        sessions' = SESSIONS.mapBy(s => Idle),
        lock' = Free,
        restocked' = 1,
        shipped' = 0,
    }

    action begin(s: str, op: Op): bool = all {
        sessions.get(s) == Idle,
        canStart(s, op),
        not(USE_LOCK) or lock == Free,
        sessions' = sessions.set(s, Running({ op: op, seen: { stock: stock, available: available } })),
        stock' = stock,
        reservations' = reservations,
        lock' = if (USE_LOCK) HeldBy(s) else lock,
        restocked' = restocked,
        shipped' = shipped,
    }

    action commit(s: str): bool = all {
        sessions.get(s) != Idle,
        sessions' = sessions.set(s, Idle),
        lock' = Free,
        val op = opOf(sessions.get(s))
        val seen = seenOf(sessions.get(s))
        val b = buyerOf(s)
        if (op == Restock) all {
            stock' = seen.stock + 1,
            reservations' = reservations,
            restocked' = restocked + 1,
            shipped' = shipped,
        } else if (op == Reserve) all {
            stock' = stock,
            reservations' = reservations.set(b, if (seen.available >= 1) Reserved else Rejected),
            restocked' = restocked,
            shipped' = shipped,
        } else if (op == Confirm) all {
            stock' = seen.stock - 1,
            reservations' = reservations.set(b, Confirmed),
            restocked' = restocked,
            shipped' = shipped + 1,
        } else all {
            stock' = stock,
            reservations' = reservations.set(b, Cancelled),
            restocked' = restocked,
            shipped' = shipped,
        },
    }

    action step = {
        nondet s = SESSIONS.oneOf()
        nondet op = Set(Restock, Reserve, Confirm, Cancel).oneOf()
        any { begin(s, op), commit(s) }
    }

    // 入荷した数は、在庫に残っているか出荷されたかのどちらか
    val noLostUpdate = restocked == stock + shipped
    val noOversell = available >= 0
    // 1 件の取り置きは 1 回しか出荷しない
    val noDoubleShip = shipped == BUYERS.filter(b => reservations.get(b) == Confirmed).size()
    // ロックの目的そのもの。実行中の操作が読んだ在庫は、書くまで古くならない
    val snapshotFresh = SESSIONS.forall(s => match sessions.get(s) {
        | Idle => true
        | Running(r) => r.seen.stock == stock
    })
}

module concurrentOperationsTest {
    import concurrentOperations(USE_LOCK = true).*

    invariant lockPreventsLostUpdate = noLostUpdate
    invariant lockPreventsOversell = noOversell
    invariant lockPreventsDoubleShip = noDoubleShip
    invariant lockKeepsSnapshotFresh = snapshotFresh

    // 探索が確定まで届いていることを確かめる。届かなければ、上の invariant は何も検査していない
    observation someoneConfirmed = BUYERS.exists(b => reservations.get(b) == Confirmed)

    run secondBeginWaitsForLockTest =
        init
            .then(begin("X1", Reserve))
            .then(begin("Y", Reserve).fail())

    run lastItemGoesToFirstBuyerTest =
        init
            .then(begin("X1", Reserve))
            .then(commit("X1"))
            .then(begin("Y", Reserve))
            .then(commit("Y"))
            .expect(reservations.get("X") == Reserved and reservations.get("Y") == Rejected)
}

module concurrentOperationsNoLock {
    import concurrentOperations(USE_LOCK = false).*

    // ロックがなければ、それぞれの壊れ方に探索が届くはず
    observation lostUpdate = not(noLostUpdate)
    observation oversold = not(noOversell)
    observation doubleShipped = not(noDoubleShip)

    run lastItemOversoldTest =
        init
            .then(begin("X1", Reserve))
            .then(begin("Y", Reserve))
            .then(commit("X1"))
            .then(commit("Y"))
            .expect(available == -1)

    run restockLostByConfirmTest =
        init
            .then(begin("X1", Reserve))
            .then(commit("X1"))
            .then(begin("X1", Confirm))
            .then(begin(ADMIN, Restock))
            .then(commit(ADMIN))
            .then(commit("X1"))
            .expect(stock == 0 and restocked == 2 and shipped == 1)

    run confirmTwiceShipsTwiceTest =
        init
            .then(begin("X1", Reserve))
            .then(commit("X1"))
            .then(begin("X1", Confirm))
            .then(begin("X2", Confirm))
            .then(commit("X1"))
            .then(commit("X2"))
            .expect(shipped == 2 and stock == 0)
}
