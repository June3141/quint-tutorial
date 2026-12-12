// 実装の構成: 商品を名前の順に並べ替えてからロックを取る
module lockOrderTest {
    import lockOrder(SORTED = true).* from "./lock_order"

    invariant sortedOrderNeverDeadlocks = not(deadlocked)

    // 探索が、2 つのセッションがともにロックを取りに行く状態に届いていることを確かめる
    observation bothLocking = SESSIONS.forall(s => isLocking(sessions.get(s)))

    run oppositeOrdersDoNotDeadlockTest =
        init
            .then(start("S1", ["A", "B"]))
            .then(start("S2", ["B", "A"]))
            .then(acquire("S1"))
            .expect(not(canAcquire("S2")))
            .then(acquire("S1"))
            .then(finish("S1"))
            .then(acquire("S2"))
            .then(acquire("S2"))
            .then(finish("S2"))
}

// リクエストに書かれた順にロックを取ると、逆の順番の 2 つが互いを待って止まる
module lockOrderUnsorted {
    import lockOrder(SORTED = false).* from "./lock_order"

    observation deadlock = deadlocked

    run oppositeOrdersDeadlockTest =
        init
            .then(start("S1", ["A", "B"]))
            .then(start("S2", ["B", "A"]))
            .then(acquire("S1"))
            .then(acquire("S2"))
            .expect(deadlocked)
}
