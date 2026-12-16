module inventoryTest {
    import inventory.* from "./inventory"

    pure val USERS = Set("alice", "bob")
    // 2 つあれば、ある商品の操作が別の商品に漏れる誤りを探索できる
    pure val PRODUCTS = Set("apple", "banana")
    // run テストで主に使う商品。もう 1 つの商品に何も起きないことも確かめる
    pure val P = "apple"
    pure val OTHER = "banana"

    def statusOf(id: int): Status = reservations.get(id).status

    def shipped(product: str): int = reservations.keys()
        .filter(id => reservations.get(id).product == product and reservations.get(id).status == Confirmed)
        .fold(
            0, (acc, id) => acc + reservations.get(id).quantity
        )

    // 取り置きを 1 件だけ作るテストで、P の在庫と、その取り置き (id 0) の状態をまとめて確かめる。
    // もう 1 つの商品は一度も入荷していないので、在庫も販売可能数も 0 のまま
    def onlyReservationIs(expectedStock: int, expectedAvailable: int, expectedStatus: Status): bool = and {
        stockOf(P) == expectedStock,
        available(P) == expectedAvailable,
        nextId == 1,
        statusOf(0) == expectedStatus,
        stockOf(OTHER) == 0,
        available(OTHER) == 0,
    }

    invariant inv1 = stock.keys().forall(p => stock.get(p) >= 0)
    invariant inv2 = PRODUCTS.forall(p => available(p) >= 0)
    invariant inv3 = PRODUCTS.forall(p => restockedOf(p) == stockOf(p) + shipped(p))
    invariant inv4 = stock.keys().forall(p => stock.get(p) <= MAX_STOCK)
    // 発行済みの ID はどれも nextId より小さい。崩れると、次の取り置きが既存の ID を受け取る
    invariant inv5 = reservations.keys().forall(id => id < nextId)
    invariant inv6 = reservations.keys().forall(id => USERS.contains(reservations.get(id).owner))
    invariant inv7 = reservations.keys().forall(id => reservations.get(id).quantity > 0)
    // 在庫のキーは入荷に成功した商品だけ。拒否した入荷がキーを作ると、Rust 実装と状態が食い違う
    invariant inv8 = stock.keys() == restocked.keys()
    // 期限は作った時刻から TTL 後。時刻は戻らないので、期限が今から TTL より先になることはない
    invariant inv9 = reservations.keys().forall(id => reservations.get(id).expiresAt <= now + TTL)

    // 探索と MBT が境界や終端状態に届いていることを確かめる。届かなければ、invariant はその状態を検査していない
    observation reachedStockLimit = stock.keys().exists(p => stock.get(p) == MAX_STOCK)
    observation someoneConfirmed = reservations.keys().exists(id => statusOf(id) == Confirmed)
    observation someoneCancelled = reservations.keys().exists(id => statusOf(id) == Cancelled)
    // 商品をまたぐ誤り (別の商品の在庫を減らす等) は、複数の商品に取り置きが並ぶ状態でしか現れない
    observation twoProductsReserved = reservations.keys()
        .filter(id => statusOf(id) == Reserved)
        .map(id => reservations.get(id).product)
        .size() >= 2
    observation rejectedAsInvalidQuantity = outcome == InvalidQuantity
    observation rejectedAsNotFound = outcome == NotFound
    observation rejectedAsNotReserved = outcome == NotReserved
    observation rejectedAsAvailableShortage = outcome == AvailableShortage
    observation rejectedAsStockLimitExceeded = outcome == StockLimitExceeded
    observation rejectedAsExpired = outcome == Expired
    // 期限切れの取り置きの数量が、販売可能数に戻っている
    observation someoneExpired = reservations.keys().exists(id => statusOf(id) == Reserved and not(active(id)))

    action doRestock = {
        // MAX_STOCK を混ぜないと上限での拒否がランダム探索と MBT に現れない
        // 0 は数量の誤り、MAX_STOCK は上限での拒否を探索と MBT に出すために混ぜる
        nondet product = PRODUCTS.oneOf()
        nondet quantity = 0.to(3).union(Set(MAX_STOCK)).oneOf()
        restock(product, quantity)
    }

    action doReserve = {
        nondet user = USERS.oneOf()
        nondet product = PRODUCTS.oneOf()
        nondet quantity = 0.to(3).oneOf()
        reserve(user, product, quantity)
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

    // 期限のちょうど手前とちょうどに届くよう、TTL - 1 と TTL を混ぜる。過ぎた時刻は 1 秒を足して届く
    action doTick = {
        nondet seconds = Set(1, TTL - 1, TTL).oneOf()
        tick(seconds)
    }

    action step = any {
        doRestock,
        doReserve,
        doConfirm,
        doCancel,
        doTick
    }

    run confirmReducesStockTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = 1.to(n).oneOf()

        init
            .then(restock(P, n))
            .then(reserve("alice", P, m))
            .expect(onlyReservationIs(n, n - m, Reserved))
            .then(confirm("alice", 0))
            .expect(onlyReservationIs(n - m, n - m, Confirmed))
    }

    run cancelRestoresAvailableTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = 1.to(n).oneOf()

        init
            .then(restock(P, n))
            .then(reserve("alice", P, m))
            .expect(onlyReservationIs(n, n - m, Reserved))
            .then(cancel("alice", 0))
            .expect(onlyReservationIs(n, n, Cancelled))
    }

    run reserveOverAvailableIsRejectedTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = (n + 1).to(n + 5).oneOf()

        init
            .then(restock(P, n))
            .then(reserve("alice", P, m))
            .expect(
                stockOf(P) == n
                and available(P) == n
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
            .then(restock(P, n))
            .then(reserve("alice", P, m))
            .then(reserve("bob", P, k))
            .expect(
                stockOf(P) == n
                and available(P) == n - m
                and nextId == 1
                and reservations.keys().size() == 1
                and outcome == AvailableShortage
            )
    }

    run restockOverLimitIsRejectedTest = {
        nondet n = 1.to(10).oneOf()

        init
            .then(restock(P, MAX_STOCK))
            .then(restock(P, n))
            .expect(
                stockOf(P) == MAX_STOCK
                and available(P) == MAX_STOCK
                and restockedOf(P) == MAX_STOCK
                and outcome == StockLimitExceeded
            )
    }

    run confirmedCannotChangeTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = 1.to(n).oneOf()

        init
            .then(restock(P, n))
            .then(reserve("alice", P, m))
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
            .then(restock(P, n))
            .then(reserve("alice", P, m))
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
            .then(restock(P, n))
            .then(reserve("alice", P, m))
            .then(confirm("bob", 0))
            .expect(onlyReservationIs(n, n - m, Reserved) and outcome == NotFound)
            .then(cancel("bob", 0))
            .expect(onlyReservationIs(n, n - m, Reserved) and outcome == NotFound)
            .then(confirm("alice", 0))
            .expect(onlyReservationIs(n - m, n - m, Confirmed))
    }

    // 商品ごとの在庫は互いに独立している。ある商品の在庫を、別の商品の取り置きや確定には使えない
    run productsAreIndependentTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = 1.to(n).oneOf()

        init
            .then(restock(P, n))
            .then(reserve("alice", OTHER, m))
            .expect(stockOf(P) == n and available(P) == n and nextId == 0 and outcome == AvailableShortage)
            .then(restock(OTHER, n))
            .then(reserve("alice", OTHER, m))
            .expect(available(P) == n and available(OTHER) == n - m and outcome == Ok)
            .then(confirm("alice", 0))
            .expect(stockOf(P) == n and stockOf(OTHER) == n - m and available(P) == n)
    }

    // 上限は商品ごと。ある商品が上限に達していても、別の商品は入荷できる
    run stockLimitIsPerProductTest = {
        nondet n = 1.to(10).oneOf()

        init
            .then(restock(P, MAX_STOCK))
            .then(restock(OTHER, n))
            .expect(stockOf(P) == MAX_STOCK and stockOf(OTHER) == n and outcome == Ok)
    }

    // 拒否した入荷は商品のキーを作らない。Rust 実装の在庫の Map と一致させるための前提
    run rejectedRestockLeavesNoProductTest =
        init
            .then(restock(P, 0))
            .expect(stock.keys().size() == 0 and outcome == InvalidQuantity)

    // 期限が来た取り置きは、誰も操作しなくても販売可能数に戻る。確定も取り消しもできない
    run expiredReservationReturnsToAvailableTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = 1.to(n).oneOf()

        init
            .then(restock(P, n))
            .then(reserve("alice", P, m))
            .then(tick(TTL))
            .expect(onlyReservationIs(n, n, Reserved))
            .then(confirm("alice", 0))
            .expect(onlyReservationIs(n, n, Reserved) and outcome == Expired)
            .then(cancel("alice", 0))
            .expect(onlyReservationIs(n, n, Reserved) and outcome == Expired)
    }

    // 期限の 1 秒前なら、まだ確定できる
    run confirmJustBeforeExpiryTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = 1.to(n).oneOf()

        init
            .then(restock(P, n))
            .then(reserve("alice", P, m))
            .then(tick(TTL - 1))
            .expect(onlyReservationIs(n, n - m, Reserved))
            .then(confirm("alice", 0))
            .expect(onlyReservationIs(n - m, n - m, Confirmed))
    }

    // 期限切れで戻った在庫は、別の人が取り置ける。元の持ち主はもう確定できない
    run expiredStockGoesToNextBuyerTest = {
        nondet n = 1.to(10).oneOf()

        init
            .then(restock(P, n))
            .then(reserve("alice", P, n))
            .then(reserve("bob", P, 1))
            .expect(outcome == AvailableShortage)
            .then(tick(TTL))
            .then(reserve("bob", P, n))
            .expect(outcome == Ok and available(P) == 0)
            .then(confirm("alice", 0))
            .expect(outcome == Expired and stockOf(P) == n)
            .then(confirm("bob", 1))
            .expect(outcome == Ok and stockOf(P) == 0)
    }

    // 確定済みの取り置きは、期限が過ぎても確定済みのまま。期限で在庫が戻ることはない
    run confirmedOutlivesExpiryTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = 1.to(n).oneOf()

        init
            .then(restock(P, n))
            .then(reserve("alice", P, m))
            .then(confirm("alice", 0))
            .then(tick(TTL + 1))
            .expect(onlyReservationIs(n - m, n - m, Confirmed))
    }
}
