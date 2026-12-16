// 実装の構成の並行性のモデルで、invariant が何手進めても成り立つことを帰納法で確かめる。
//   1. 初期状態で IndInv が成り立つ
//   2. IndInv が成り立つ任意の状態から 1 手進めても IndInv が成り立つ
// 作り方は spec/inventory/inventory_inductive.qnt と同じで、任意の状態を作る側と確かめる側を分ける
module concurrentOperationsInductive {
    import concurrentOperations(USE_LOCK = true, PER_PRODUCT_LOCK = true, ATOMIC_ID = true).* from "./concurrent_operations"

    pure val OPS = Set(Restock, Reserve, Confirm, Cancel)
    pure val STATUSES = Set(None, Reserved, Confirmed, Cancelled, Rejected)
    pure val LOCK_KEYS = PRODUCTS.union(Set(ALL))
    // 作る側で、ロックを誰も持たないことを表す名前
    pure val NOBODY = ""

    def Shape = and {
        stock.keys() == PRODUCTS,
        restocked.keys() == PRODUCTS,
        shipped.keys() == PRODUCTS,
        reservations.keys() == BUYERS,
        sessions.keys() == SESSIONS,
        locks.keys() == LOCK_KEYS,
        // 負だと、次に発行する ID が「未発行」を表す -1 や、ほかの負の値と重なる
        nextId >= 0,
    }

    // 発行した ID は nextId より小さい。これがないと、新しい ID が既存の ID と重ならないことを言えない
    def reservationsWellFormed = BUYERS.forall(b => {
        val r = reservations.get(b)
        if (r.status == None or r.status == Rejected) r.id == -1
        else and { r.id >= 0, r.id < nextId, PRODUCTS.contains(r.product) }
    })

    // 実行中の操作は、自分の商品のロックを持ち、始めたときの条件がまだ成り立っている。
    // 読んだ在庫と販売可能数が今の値と同じなので、読んだ値から書く値を計算しても今の値から計算したのと変わらない
    def sessionsWellFormed = SESSIONS.forall(s => match sessions.get(s) {
        | Idle => true
        | Busy(r) => and {
            PRODUCTS.contains(r.product),
            locks.get(r.product) == HeldBy(s),
            r.seen.stock == stock.get(r.product),
            r.seen.available == available(r.product),
            if (s == ADMIN) r.op == Restock
            else {
                val res = reservations.get(buyerOf(s))
                if (r.op == Reserve) and { res.status == None, s != "X2" }
                else and { r.op == Confirm or r.op == Cancel, res.status == Reserved, res.product == r.product }
            },
        }
    })

    // ロックを持つのは、その商品で実行中の操作だけ。商品ごとのロックなので、全体の鍵は使わない
    def locksWellFormed = and {
        locks.get(ALL) == Free,
        PRODUCTS.forall(p => match locks.get(p) {
            | Free => true
            | HeldBy(s) => and { SESSIONS.contains(s), isBusy(sessions.get(s)), runningOf(sessions.get(s)).product == p }
        }),
    }

    def Invariants = and { noLostUpdate, noOversell, noDoubleShip, uniqueIds, snapshotFresh }

    def IndInv = and { Shape, reservationsWellFormed, sessionsWellFormed, locksWellFormed, Invariants }

    // 作る側: Shape を満たす状態を漏れなく作る。範囲が無限の項目は、項目ごとの関数を選んでから組み立てる
    def StateSpace = and {
        stock.in(PRODUCTS.setOfMaps(Int)),
        restocked.in(PRODUCTS.setOfMaps(Int)),
        shipped.in(PRODUCTS.setOfMaps(Int)),
        nextId.in(Int),
        BUYERS.setOfMaps(STATUSES).exists(statuses =>
        BUYERS.setOfMaps(PRODUCTS.union(Set(""))).exists(products =>
        BUYERS.setOfMaps(Int).exists(ids =>
            reservations == BUYERS.mapBy(b => { status: statuses.get(b), product: products.get(b), id: ids.get(b) })
        ))),
        SESSIONS.setOfMaps(Bool).exists(busy =>
        SESSIONS.setOfMaps(OPS).exists(ops =>
        SESSIONS.setOfMaps(PRODUCTS).exists(products =>
        SESSIONS.setOfMaps(Int).exists(seenStock =>
        SESSIONS.setOfMaps(Int).exists(seenAvailable =>
        SESSIONS.setOfMaps(Int).exists(seenNextId =>
            sessions == SESSIONS.mapBy(s =>
                if (busy.get(s)) Busy({
                    op: ops.get(s),
                    product: products.get(s),
                    seen: { stock: seenStock.get(s), available: seenAvailable.get(s), nextId: seenNextId.get(s) },
                })
                else Idle
            )
        )))))),
        LOCK_KEYS.setOfMaps(SESSIONS.union(Set(NOBODY))).exists(holders =>
            locks == LOCK_KEYS.mapBy(k => if (holders.get(k) == NOBODY) Free else HeldBy(holders.get(k)))
        ),
    }

    action AnyIndInvState = and { StateSpace, IndInv }
}
