// 実装の構成: 商品を名前の順に並べ替えてから先のロックを取り、行のない商品に当たったらバッチを拒否する
module lockOrderTest {
    import lockOrder(SORTED = true, FAIL_ON_MISSING = true).* from "./lock_order"

    invariant sortedOrderNeverDeadlocks = not(deadlocked)

    // 探索が、2 つのセッションがともにロックを取りに行く状態と、待たされる状態に届いていることを確かめる
    observation bothLocking = SESSIONS.forall(s => isLocking(sessions.get(s)))
    observation someoneWaiting = SESSIONS.exists(s => waiting(s))

    run oppositeOrdersDoNotDeadlockTest =
        initWith(PRODUCTS)
            .then(start("S1", ["A", "B"]))
            .then(start("S2", ["B", "A"]))
            .then(acquire("S1"))
            .expect(waiting("S2"))
            .then(acquire("S1"))
            .then(reserve("S1"))
            .then(reserve("S1"))
            .then(finish("S1"))
            .then(acquire("S2"))
            .then(acquire("S2"))
            .then(reserve("S2"))
            .then(reserve("S2"))
            .then(finish("S2"))
            .expect(SESSIONS.forall(s => sessions.get(s) == Idle))

    // 未入荷の A を含むバッチは、先のロックで拒否されて何もロックを持たずに終わる
    run missingProductRejectsBatchTest =
        initWith(Set("B"))
            .then(start("S1", ["B", "A"]))
            .then(acquire("S1"))
            .expect(sessions.get("S1") == Idle and locks.get("B") == Free)
}

// リクエストに書かれた順にロックを取ると、逆の順番の 2 つが互いを待って止まる
module lockOrderUnsorted {
    import lockOrder(SORTED = false, FAIL_ON_MISSING = true).* from "./lock_order"

    observation deadlock = deadlocked

    run oppositeOrdersDeadlockTest =
        initWith(PRODUCTS)
            .then(start("S1", ["A", "B"]))
            .then(start("S2", ["B", "A"]))
            .then(acquire("S1"))
            .then(acquire("S2"))
            .expect(deadlocked)
}

// 名前の順に並べても、行のない商品を先のロックで素通りすると、取り置くときに取り直すロックで順番が崩れる。
// 素通りした後に初めての入荷が行を作ると、後から来たバッチはその行を先にロックできる
module lockOrderSkipMissing {
    import lockOrder(SORTED = true, FAIL_ON_MISSING = false).* from "./lock_order"

    observation deadlock = deadlocked

    run restockBetweenLocksDeadlocksTest =
        initWith(Set("B"))
            .then(start("S1", ["B", "A"]))
            .then(acquire("S1"))
            .then(acquire("S1"))
            .then(restock("A"))
            .then(start("S2", ["B", "A"]))
            .then(acquire("S2"))
            .then(reserve("S1"))
            .expect(deadlocked)
}
