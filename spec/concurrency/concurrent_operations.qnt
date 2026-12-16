// 入荷・取り置き・確定・取り消しが、2 つの商品に対して同時に走るモデル。
// 実装は各操作で在庫を読み、ドメインで計算した在庫数をそのまま書き戻す。
// 読んでから書くまでに他の操作が割り込むと、先に書かれた更新を上書きして失う
module concurrentOperations {
    // ロックなしの版も検査用モジュールとして残し、「ロックがないと壊れる」ことも CI で確かめる。
    // ロックなしでも壊れないモデルになったら、ロックありの検査は何も示していないことになる
    const USE_LOCK: bool
    // true なら商品ごとの行をロックし、別の商品への操作は並行に走る。false なら全操作が 1 つのロックを取り合う
    const PER_PRODUCT_LOCK: bool
    // true なら取り置き ID を書く瞬間に採番する (DB のシーケンス)。
    // false なら読んだときの次の ID を覚えておき、書くときに +1 して書き戻す
    const ATOMIC_ID: bool

    type Op = Restock | Reserve | Confirm | Cancel

    type Status = None | Reserved | Confirmed | Cancelled | Rejected

    // 購入者ごとに取り置きは 1 件。実装では取り置きは行ごとに保存されるので、在庫数のように上書きで失われることはない
    type Reservation = { status: Status, product: str, id: int }

    type Snapshot = { stock: int, available: int, nextId: int }

    type Running = { op: Op, product: str, seen: Snapshot }

    type Session = Idle | Busy(Running)

    type Lock = Free | HeldBy(str)

    pure val PRODUCTS = Set("A", "B")
    pure val ADMIN = "admin"
    pure val BUYERS = Set("X", "Y")
    // X は 2 つの操作を同時に走らせられる。同じ取り置きへの確定が重なる場合を探索に含めるため
    pure val SESSIONS = Set(ADMIN, "X1", "X2", "Y")
    // 全体で 1 つのロックを使うときの鍵の名前
    pure val ALL = "all"

    pure def buyerOf(s: str): str = if (s == "X1" or s == "X2") "X" else s

    pure def lockKey(product: str): str = if (PER_PRODUCT_LOCK) product else ALL

    pure def runningOf(s: Session): Running = match s {
        | Busy(r) => r
        | Idle => { op: Restock, product: "", seen: { stock: 0, available: 0, nextId: 0 } }
    }

    pure def isBusy(s: Session): bool = match s {
        | Busy(_) => true
        | Idle => false
    }

    var stock: str -> int
    var reservations: str -> Reservation
    var sessions: str -> Session
    var locks: str -> Lock
    var nextId: int

    // 検査専用。実際に起きた入荷と確定の回数を、上書きの影響を受けずに数える
    var restocked: str -> int
    var shipped: str -> int

    def reservedOf(product: str): int =
        BUYERS.filter(b => reservations.get(b).product == product and reservations.get(b).status == Reserved).size()

    def available(product: str): int = stock.get(product) - reservedOf(product)

    // その操作をその商品で今始められるか。始めた時点の取り置きの状態だけで決まり、書くときには確かめ直さない
    def canStart(s: str, op: Op, product: str): bool =
        if (s == ADMIN) op == Restock
        else {
            val r = reservations.get(buyerOf(s))
            // 取り置きは購入者ごとに 1 件だけなので、X2 は取り置かない。
            // X1 と X2 が別の商品を同時に取り置くと、後から書いた方が 1 件の枠を上書きしてしまう
            if (r.status == None) op == Reserve and s != "X2"
            else r.status == Reserved and (op == Confirm or op == Cancel) and r.product == product
        }

    action init = all {
        stock' = PRODUCTS.mapBy(p => 1),
        reservations' = BUYERS.mapBy(b => { status: None, product: "", id: -1 }),
        sessions' = SESSIONS.mapBy(s => Idle),
        locks' = PRODUCTS.union(Set(ALL)).mapBy(k => Free),
        nextId' = 0,
        restocked' = PRODUCTS.mapBy(p => 1),
        shipped' = PRODUCTS.mapBy(p => 0),
    }

    action begin(s: str, op: Op, product: str): bool = all {
        not(isBusy(sessions.get(s))),
        canStart(s, op, product),
        not(USE_LOCK) or locks.get(lockKey(product)) == Free,
        sessions' = sessions.set(s, Busy({
            op: op,
            product: product,
            seen: { stock: stock.get(product), available: available(product), nextId: nextId },
        })),
        stock' = stock,
        reservations' = reservations,
        locks' = if (USE_LOCK) locks.set(lockKey(product), HeldBy(s)) else locks,
        nextId' = nextId,
        restocked' = restocked,
        shipped' = shipped,
    }

    action commitRestock(r: Running): bool = all {
        stock' = stock.set(r.product, r.seen.stock + 1),
        reservations' = reservations,
        nextId' = nextId,
        restocked' = restocked.setBy(r.product, n => n + 1),
        shipped' = shipped,
    }

    action commitReserve(b: str, r: Running): bool = {
        val id = if (ATOMIC_ID) nextId else r.seen.nextId
        if (r.seen.available >= 1) all {
            stock' = stock,
            reservations' = reservations.set(b, { status: Reserved, product: r.product, id: id }),
            nextId' = id + 1,
            restocked' = restocked,
            shipped' = shipped,
        } else all {
            stock' = stock,
            reservations' = reservations.set(b, { status: Rejected, product: r.product, id: -1 }),
            nextId' = nextId,
            restocked' = restocked,
            shipped' = shipped,
        }
    }

    action commitConfirm(b: str, r: Running): bool = all {
        stock' = stock.set(r.product, r.seen.stock - 1),
        reservations' = reservations.setBy(b, x => { ...x, status: Confirmed }),
        nextId' = nextId,
        restocked' = restocked,
        shipped' = shipped.setBy(r.product, n => n + 1),
    }

    action commitCancel(b: str): bool = all {
        stock' = stock,
        reservations' = reservations.setBy(b, x => { ...x, status: Cancelled }),
        nextId' = nextId,
        restocked' = restocked,
        shipped' = shipped,
    }

    action commit(s: str): bool = all {
        isBusy(sessions.get(s)),
        val r = runningOf(sessions.get(s))
        all {
            sessions' = sessions.set(s, Idle),
            locks' = if (USE_LOCK) locks.set(lockKey(r.product), Free) else locks,
            if (r.op == Restock) commitRestock(r)
            else if (r.op == Reserve) commitReserve(buyerOf(s), r)
            else if (r.op == Confirm) commitConfirm(buyerOf(s), r)
            else commitCancel(buyerOf(s)),
        },
    }

    action step = {
        nondet s = SESSIONS.oneOf()
        nondet op = Set(Restock, Reserve, Confirm, Cancel).oneOf()
        nondet product = PRODUCTS.oneOf()
        any { begin(s, op, product), commit(s) }
    }

    // 入荷した数は、在庫に残っているか出荷されたかのどちらか
    val noLostUpdate = PRODUCTS.forall(p => restocked.get(p) == stock.get(p) + shipped.get(p))
    val noOversell = PRODUCTS.forall(p => available(p) >= 0)
    // 1 件の取り置きは 1 回しか出荷しない
    val noDoubleShip = PRODUCTS.forall(p =>
        shipped.get(p) == BUYERS.filter(b => reservations.get(b).product == p and reservations.get(b).status == Confirmed).size()
    )
    // 発行した取り置き ID は重ならない。重なると、実装では主キーの重複で取り置きが失敗する
    val uniqueIds = tuples(BUYERS, BUYERS).forall(((b1, b2)) =>
        b1 == b2 or reservations.get(b1).id < 0 or reservations.get(b1).id != reservations.get(b2).id
    )
    // ロックの目的そのもの。実行中の操作が読んだ在庫は、書くまで古くならない
    val snapshotFresh = SESSIONS.forall(s => match sessions.get(s) {
        | Idle => true
        | Busy(r) => r.seen.stock == stock.get(r.product)
    })
    // 別の商品への操作が同時に実行中。商品ごとのロックで並行に走れることを示す
    val runsInParallel = tuples(SESSIONS, SESSIONS).exists(((s1, s2)) => and {
        isBusy(sessions.get(s1)),
        isBusy(sessions.get(s2)),
        runningOf(sessions.get(s1)).product != runningOf(sessions.get(s2)).product,
    })
}
