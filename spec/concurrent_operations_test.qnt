module concurrentOperationsTest {
    import concurrentOperations(USE_LOCK = true).* from "./concurrent_operations"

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
    import concurrentOperations(USE_LOCK = false).* from "./concurrent_operations"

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
