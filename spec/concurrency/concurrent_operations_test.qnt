// 実装の構成: 商品ごとのロックと、DB のシーケンスによる取り置き ID の採番
module concurrentOperationsTest {
    import concurrentOperations(USE_LOCK = true, PER_PRODUCT_LOCK = true, ATOMIC_ID = true).* from "./concurrent_operations"

    invariant lockPreventsLostUpdate = noLostUpdate
    invariant lockPreventsOversell = noOversell
    invariant lockPreventsDoubleShip = noDoubleShip
    invariant sequenceKeepsIdsUnique = uniqueIds
    invariant lockKeepsSnapshotFresh = snapshotFresh

    // 探索が確定まで届いていることを確かめる。届かなければ、上の invariant は何も検査していない
    observation someoneConfirmed = BUYERS.exists(b => reservations.get(b).status == Confirmed)
    // 商品ごとのロックの目的。別の商品への操作が同時に走る状態に届くことを確かめる
    observation parallel = runsInParallel

    run secondBeginOnSameProductWaitsForLockTest =
        init
            .then(begin("X1", Reserve, "A"))
            .then(begin("Y", Reserve, "A").fail())

    run otherProductDoesNotWaitTest =
        init
            .then(begin("X1", Reserve, "A"))
            .then(begin("Y", Reserve, "B"))
            .then(commit("Y"))
            .then(commit("X1"))
            .expect(reservations.get("X").id != reservations.get("Y").id)

    run lastItemGoesToFirstBuyerTest =
        init
            .then(begin("X1", Reserve, "A"))
            .then(commit("X1"))
            .then(begin("Y", Reserve, "A"))
            .then(commit("Y"))
            .expect(reservations.get("X").status == Reserved and reservations.get("Y").status == Rejected)
}

module concurrentOperationsNoLock {
    import concurrentOperations(USE_LOCK = false, PER_PRODUCT_LOCK = true, ATOMIC_ID = true).* from "./concurrent_operations"

    // ロックがなければ、それぞれの壊れ方に探索が届くはず
    observation lostUpdate = not(noLostUpdate)
    observation oversold = not(noOversell)
    observation doubleShipped = not(noDoubleShip)

    run lastItemOversoldTest =
        init
            .then(begin("X1", Reserve, "A"))
            .then(begin("Y", Reserve, "A"))
            .then(commit("X1"))
            .then(commit("Y"))
            .expect(available("A") == -1)

    run restockLostByConfirmTest =
        init
            .then(begin("X1", Reserve, "A"))
            .then(commit("X1"))
            .then(begin("X1", Confirm, "A"))
            .then(begin(ADMIN, Restock, "A"))
            .then(commit(ADMIN))
            .then(commit("X1"))
            .expect(stock.get("A") == 0 and restocked.get("A") == 2 and shipped.get("A") == 1)

    run confirmTwiceShipsTwiceTest =
        init
            .then(begin("X1", Reserve, "A"))
            .then(commit("X1"))
            .then(begin("X1", Confirm, "A"))
            .then(begin("X2", Confirm, "A"))
            .then(commit("X1"))
            .then(commit("X2"))
            .expect(shipped.get("A") == 2 and stock.get("A") == 0)
}

// 商品ごとのロックにしたまま、次の ID を読んで +1 して書き戻す採番を続けた場合。
// 全体のロックなら採番も直列化されるが、商品ごとのロックでは別の商品の取り置きが同じ ID を読む
module concurrentOperationsSharedCounter {
    import concurrentOperations(USE_LOCK = true, PER_PRODUCT_LOCK = true, ATOMIC_ID = false).* from "./concurrent_operations"

    observation duplicateId = not(uniqueIds)

    run sameIdForOtherProductTest =
        init
            .then(begin("X1", Reserve, "A"))
            .then(begin("Y", Reserve, "B"))
            .then(commit("X1"))
            .then(commit("Y"))
            .expect(reservations.get("X").id == 0 and reservations.get("Y").id == 0)
}

// 全体のロックなら、読んで +1 する採番でも ID は重ならない。商品ごとのロックにする前の実装の構成
module concurrentOperationsGlobalLock {
    import concurrentOperations(USE_LOCK = true, PER_PRODUCT_LOCK = false, ATOMIC_ID = false).* from "./concurrent_operations"

    invariant globalLockKeepsIdsUnique = uniqueIds
    invariant globalLockPreventsLostUpdate = noLostUpdate
    invariant globalLockPreventsOversell = noOversell
    invariant globalLockPreventsDoubleShip = noDoubleShip
}
