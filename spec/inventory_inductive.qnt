// 在庫の invariant が、何手進めても成り立つことを帰納法で確かめる。
//   1. 初期状態で IndInv が成り立つ
//   2. IndInv が成り立つ任意の状態から 1 手進めても IndInv が成り立つ
// Apalache は任意の状態を作る式 (StateSpace) を否定できないので、作る側と確かめる側を分ける。
// 作る側の StateSpace は、確かめる側の Shape を満たす状態を、取り置き MAX_RESERVATIONS 件まで漏れなく作る
module inventoryInductive {
    import inventory.* from "./inventory"
    import inventoryTest.* from "./inventory_test"

    pure val STATUSES = Set(Reserved, Confirmed, Cancelled)
    pure val QUANTITIES = 1.to(3)
    pure val MAX_RESERVATIONS = 5
    // Apalache は関数の定義域に定数の範囲しか受けないので、件数ごとの ID の集合を並べる
    pure val IDS_BELOW = Map(0 -> Set(), 1 -> Set(0), 2 -> Set(0, 1), 3 -> Set(0, 1, 2), 4 -> Set(0, 1, 2, 3), 5 -> Set(0, 1, 2, 3, 4))

    // 確かめる側: 変数の形。状態を作らないので、範囲の上限は持たない
    def Shape = and {
        stock.keys().subseteq(PRODUCTS),
        restocked.keys().subseteq(PRODUCTS),
        now >= 0,
        nextId >= 0,
        // 取り置きは消えないので、発行済みの ID 0 から nextId - 1 がすべてある
        reservations.keys().size() == nextId,
        reservations.keys().forall(id => id >= 0),
        reservations.keys().forall(id => and {
            PRODUCTS.contains(reservations.get(id).product),
            QUANTITIES.contains(reservations.get(id).quantity),
            reservations.get(id).expiresAt >= 0,
        }),
    }

    def Invariants = and { inv1, inv2, inv3, inv4, inv5, inv6, inv7, inv8, inv9 }

    // 補強の性質を足さなくても、inventoryTest の invariant だけで帰納的になる
    def IndInv = and { Shape, Invariants }

    // 作る側: Shape を満たす状態を、取り置き MAX_RESERVATIONS 件まで作る。
    // 無限の範囲を持つレコードの集合は作れないので、項目ごとの関数を選んでから取り置きを組み立てる
    def StateSpace = and {
        PRODUCTS.powerset().exists(ps => stock.in(ps.setOfMaps(Nat))),
        PRODUCTS.powerset().exists(ps => restocked.in(ps.setOfMaps(Nat))),
        now.in(Nat),
        outcome.in(Set(Ok, InvalidQuantity, NotFound, NotReserved, AvailableShortage, StockLimitExceeded, Expired)),
        0.to(MAX_RESERVATIONS).exists(n => and {
            nextId == n,
            val ids = IDS_BELOW.get(n)
            ids.setOfMaps(USERS).exists(owners =>
            ids.setOfMaps(PRODUCTS).exists(products =>
            ids.setOfMaps(QUANTITIES).exists(quantities =>
            ids.setOfMaps(STATUSES).exists(statuses =>
            ids.setOfMaps(Nat).exists(expiries =>
                reservations == ids.mapBy(id => {
                    owner: owners.get(id),
                    product: products.get(id),
                    quantity: quantities.get(id),
                    status: statuses.get(id),
                    expiresAt: expiries.get(id),
                })
            ))))),
        }),
    }

    action AnyIndInvState = and { StateSpace, IndInv }
}
