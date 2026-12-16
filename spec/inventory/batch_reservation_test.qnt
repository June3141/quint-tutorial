// 1 件ずつの操作にまとめての取り置きを混ぜても、在庫の invariant が破れないことを確かめる
module batchReservationTest {
    import inventory.* from "./inventory"
    import inventoryTest.* from "./inventory_test"
    import batchReservation.* from "./batch_reservation"

    // 実装の上限 (MAX_BATCH_ITEMS) より小さいが、同じ商品を 2 回書く場合と、商品をまたぐ場合に届けば足りる
    pure val MAX_ITEMS = 3

    pure val ITEMS = tuples(PRODUCTS, 0.to(3)).map(((product, quantity)) => { product: product, quantity: quantity })

    invariant batchKeepsInventoryInvariants = and { inv1, inv2, inv3, inv4, inv5, inv6, inv7, inv8, inv9 }

    action doReserveBatch = {
        nondet user = USERS.oneOf()
        nondet n = 0.to(MAX_ITEMS).oneOf()
        nondet a = ITEMS.oneOf()
        nondet b = ITEMS.oneOf()
        nondet c = ITEMS.oneOf()
        reserveBatch(user, [a, b, c].slice(0, n))
    }

    action batchStep = any {
        doRestock,
        doReserve,
        doReserveBatch,
        doConfirm,
        doCancel,
        doTick
    }

    // 全部通ると、書かれた順に ID を振る
    run batchReservesInRequestOrderTest =
        init
            .then(restock(P, 5))
            .then(restock(OTHER, 1))
            .then(reserveBatch("alice", [{ product: OTHER, quantity: 1 }, { product: P, quantity: 2 }]))
            .expect(and {
                outcome == Ok,
                nextId == 2,
                reservations.get(0).product == OTHER,
                reservations.get(1).product == P,
                available(P) == 3,
                available(OTHER) == 0,
            })

    // 同じ商品を 2 回書くと、2 つ目は 1 つ目を取り置いた後の販売可能数と比べる。拒否されたら 1 つ目も取り置かない
    run batchIsAllOrNothingTest =
        init
            .then(restock(P, 5))
            .then(reserveBatch("alice", [{ product: P, quantity: 3 }, { product: P, quantity: 3 }]))
            .expect(and {
                outcome == AvailableShortage,
                nextId == 0,
                reservations.keys().size() == 0,
                available(P) == 5,
            })

    run batchEmptyIsInvalidQuantityTest =
        init
            .then(reserveBatch("alice", List()))
            .expect(outcome == InvalidQuantity)

    // 数量 0 の要素があれば、在庫が足りない要素が前にあっても後にあっても InvalidQuantity。
    // 要素を順に確かめると、在庫が足りない要素が前にあるときだけ AvailableShortage になる
    run batchZeroQuantityIsRejectedBeforeShortageTest =
        init
            .then(restock(OTHER, 1))
            .then(reserveBatch("alice", [{ product: P, quantity: 1 }, { product: OTHER, quantity: 0 }]))
            .expect(and { outcome == InvalidQuantity, nextId == 0 })
            .then(reserveBatch("alice", [{ product: OTHER, quantity: 0 }, { product: P, quantity: 1 }]))
            .expect(and { outcome == InvalidQuantity, nextId == 0 })
}
