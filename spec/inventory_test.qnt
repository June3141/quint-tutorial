module inventoryTest {
    import inventory.* from "./inventory"

    pure val USERS = Set("alice", "bob")

    def statusOf(id: int): Status = reservations.get(id).status

    def shipped: int = reservations.keys()
        .filter(id => reservations.get(id).status == Confirmed)
        .fold(
            0, (acc, id) => acc + reservations.get(id).quantity
        )

    // 取り置きを 1 件だけ作るテストで、在庫と、その取り置き (id 0) の状態をまとめて確かめる
    def onlyReservationIs(expectedStock: int, expectedAvailable: int, expectedStatus: Status): bool = and {
        stock == expectedStock,
        available == expectedAvailable,
        nextId == 1,
        statusOf(0) == expectedStatus,
    }

    invariant inv1 = stock >= 0
    invariant inv2 = available >= 0
    invariant inv3 = restocked == stock + shipped
    invariant inv4 = stock <= MAX_STOCK
    // 発行済みの ID はどれも nextId より小さい。崩れると、次の取り置きが既存の ID を受け取る
    invariant inv5 = reservations.keys().forall(id => id < nextId)
    invariant inv6 = reservations.keys().forall(id => USERS.contains(reservations.get(id).owner))
    invariant inv7 = reservations.keys().forall(id => reservations.get(id).quantity > 0)

    // 探索と MBT が境界や終端状態に届いていることを確かめる。届かなければ、invariant はその状態を検査していない
    observation reachedStockLimit = stock == MAX_STOCK
    observation someoneConfirmed = reservations.keys().exists(id => statusOf(id) == Confirmed)
    observation someoneCancelled = reservations.keys().exists(id => statusOf(id) == Cancelled)
    observation rejectedAsInvalidQuantity = outcome == InvalidQuantity
    observation rejectedAsNotFound = outcome == NotFound
    observation rejectedAsNotReserved = outcome == NotReserved
    observation rejectedAsAvailableShortage = outcome == AvailableShortage
    observation rejectedAsStockLimitExceeded = outcome == StockLimitExceeded

    action doRestock = {
        // MAX_STOCK を混ぜないと上限での拒否がランダム探索と MBT に現れない
        // 0 は数量の誤り、MAX_STOCK は上限での拒否を探索と MBT に出すために混ぜる
        nondet quantity = 0.to(3).union(Set(MAX_STOCK)).oneOf()
        restock(quantity)
    }

    action doReserve = {
        nondet user = USERS.oneOf()
        nondet quantity = 0.to(3).oneOf()
        reserve(user, quantity)
    }

    // 持ち主以外の操作も選ばれるよう、user は id と独立に選ぶ。
    // 未発行の ID (nextId) も混ぜ、存在しない取り置きへの操作も探索に出す
    action doConfirm = {
        nondet user = USERS.oneOf()
        nondet id = reservations.keys().union(Set(nextId)).oneOf()
        confirm(user, id)
    }

    action doCancel = {
        nondet user = USERS.oneOf()
        nondet id = reservations.keys().union(Set(nextId)).oneOf()
        cancel(user, id)
    }

    action step = any {
        doRestock,
        doReserve,
        doConfirm,
        doCancel
    }

    run confirmReducesStockTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = 1.to(n).oneOf()

        init
            .then(restock(n))
            .then(reserve("alice", m))
            .expect(onlyReservationIs(n, n - m, Reserved))
            .then(confirm("alice", 0))
            .expect(onlyReservationIs(n - m, n - m, Confirmed))
    }

    run cancelRestoresAvailableTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = 1.to(n).oneOf()

        init
            .then(restock(n))
            .then(reserve("alice", m))
            .expect(onlyReservationIs(n, n - m, Reserved))
            .then(cancel("alice", 0))
            .expect(onlyReservationIs(n, n, Cancelled))
    }

    run reserveOverAvailableIsRejectedTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = (n + 1).to(n + 5).oneOf()

        init
            .then(restock(n))
            .then(reserve("alice", m))
            .expect(
                stock == n
                and available == n
                and nextId == 0
                and reservations.keys().size() == 0
                and outcome == AvailableShortage
            )
    }

    // 取り置きが 1 件もないと available == stock なので、在庫数と比べる誤りを区別できない。
    // 先に取り置いてから、在庫数以内だが販売可能数を超える数量を試す
    run reserveOverAvailableWithReservationsIsRejectedTest = {
        nondet n = 2.to(10).oneOf()
        nondet m = 1.to(n - 1).oneOf()
        nondet k = (n - m + 1).to(n).oneOf()

        init
            .then(restock(n))
            .then(reserve("alice", m))
            .then(reserve("bob", k))
            .expect(
                stock == n
                and available == n - m
                and nextId == 1
                and reservations.keys().size() == 1
                and outcome == AvailableShortage
            )
    }

    run restockOverLimitIsRejectedTest = {
        nondet n = 1.to(10).oneOf()

        init
            .then(restock(MAX_STOCK))
            .then(restock(n))
            .expect(
                stock == MAX_STOCK
                and available == MAX_STOCK
                and restocked == MAX_STOCK
                and outcome == StockLimitExceeded
            )
    }

    run confirmedCannotChangeTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = 1.to(n).oneOf()

        init
            .then(restock(n))
            .then(reserve("alice", m))
            .then(confirm("alice", 0))
            .expect(onlyReservationIs(n - m, n - m, Confirmed))
            .then(cancel("alice", 0))
            .expect(onlyReservationIs(n - m, n - m, Confirmed) and outcome == NotReserved)
            .then(confirm("alice", 0))
            .expect(onlyReservationIs(n - m, n - m, Confirmed) and outcome == NotReserved)
    }

    run cancelledCannotChangeTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = 1.to(n).oneOf()

        init
            .then(restock(n))
            .then(reserve("alice", m))
            .then(cancel("alice", 0))
            .expect(onlyReservationIs(n, n, Cancelled))
            .then(confirm("alice", 0))
            .expect(onlyReservationIs(n, n, Cancelled) and outcome == NotReserved)
            .then(cancel("alice", 0))
            .expect(onlyReservationIs(n, n, Cancelled) and outcome == NotReserved)
    }

    run othersCannotTouchReservationTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = 1.to(n).oneOf()

        init
            .then(restock(n))
            .then(reserve("alice", m))
            .then(confirm("bob", 0))
            .expect(onlyReservationIs(n, n - m, Reserved) and outcome == NotFound)
            .then(cancel("bob", 0))
            .expect(onlyReservationIs(n, n - m, Reserved) and outcome == NotFound)
            .then(confirm("alice", 0))
            .expect(onlyReservationIs(n - m, n - m, Confirmed))
    }
}
