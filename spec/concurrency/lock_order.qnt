// 複数の商品をまとめて取り置くとき、商品の行のロックを順に取るモデル。
// 取り置きの中身は扱わず、ロックを取る順番だけを見る。
// まず先にまとめてロックを取り (acquire)、次にリクエストの順に商品ごとに取り置く (reserve)。
// 取り置くときも商品のロックを取るので、先に取れていない商品があると、ここで順番が崩れる。
// ロックは全部終えてから、まとめて放す
module lockOrder {
    // true なら、商品を名前の順に並べ替えてから先のロックを取る。false なら、リクエストに書かれた順に取る
    const SORTED: bool
    // true なら、先のロックで行のない商品に当たった時点でバッチを拒否する。
    // 行のない商品は販売可能数 0 なので、どのみち取り置きは拒否される
    const FAIL_ON_MISSING: bool

    type Session = Idle | Locking({ order: List[str], request: List[str], held: int, reserved: int })

    type Lock = Free | HeldBy(str)

    pure val PRODUCTS = Set("A", "B")
    pure val SESSIONS = Set("S1", "S2")
    // リクエストに書かれうる商品の順番
    pure val ORDERS = Set(["A", "B"], ["B", "A"])

    pure def sorted(order: List[str]): List[str] = if (SORTED) ["A", "B"] else order

    var sessions: str -> Session
    var locks: str -> Lock
    // 行がある商品。入荷したことのない商品には行がなく、ロックできない。行は入荷で作られ、消えない
    var rows: Set[str]

    pure def lockingOf(s: Session): { order: List[str], request: List[str], held: int, reserved: int } = match s {
        | Locking(l) => l
        | Idle => { order: [], request: [], held: 0, reserved: 0 }
    }

    pure def isLocking(s: Session): bool = match s {
        | Locking(_) => true
        | Idle => false
    }

    // 自分が持っているか空いていれば、ロックを取れる
    def available(s: str, p: str): bool = locks.get(p) == Free or locks.get(p) == HeldBy(s)

    // 先のロックの段階で、次に取る商品
    def acquiring(s: str): bool = {
        val l = lockingOf(sessions.get(s))
        isLocking(sessions.get(s)) and l.held < l.order.length()
    }

    // 取り置きの段階で、次に取り置く商品
    def reserving(s: str): bool = {
        val l = lockingOf(sessions.get(s))
        isLocking(sessions.get(s)) and l.held == l.order.length() and l.reserved < l.request.length()
    }

    def nextProduct(s: str): str = {
        val l = lockingOf(sessions.get(s))
        if (acquiring(s)) l.order[l.held] else l.request[l.reserved]
    }

    // 行のある商品のロックを、ほかのセッションが持っていて待たされる
    def waiting(s: str): bool = and {
        acquiring(s) or reserving(s),
        rows.contains(nextProduct(s)),
        not(available(s, nextProduct(s))),
    }

    def canFinish(s: str): bool = {
        val l = lockingOf(sessions.get(s))
        isLocking(sessions.get(s)) and l.held == l.order.length() and l.reserved == l.request.length()
    }

    def released(s: str): str -> Lock =
        locks.keys().mapBy(p => if (locks.get(p) == HeldBy(s)) Free else locks.get(p))

    action initWith(initialRows: Set[str]): bool = all {
        sessions' = SESSIONS.mapBy(s => Idle),
        locks' = PRODUCTS.mapBy(p => Free),
        rows' = initialRows,
    }

    // 入荷済みの商品の組み合わせはどれでも始められる
    action init = {
        nondet initialRows = PRODUCTS.powerset().oneOf()
        initWith(initialRows)
    }

    action start(s: str, order: List[str]): bool = all {
        not(isLocking(sessions.get(s))),
        sessions' = sessions.set(s, Locking({ order: sorted(order), request: order, held: 0, reserved: 0 })),
        locks' = locks,
        rows' = rows,
    }

    // 拒否してトランザクションごと取り消し、取ったロックを放す
    action abort(s: str): bool = all {
        sessions' = sessions.set(s, Idle),
        locks' = released(s),
        rows' = rows,
    }

    // 先にロックを取る。行のない商品はロックできないので、素通りするか、バッチを拒否する
    action acquire(s: str): bool = all {
        acquiring(s),
        val l = lockingOf(sessions.get(s))
        val p = l.order[l.held]
        if (not(rows.contains(p)))
            if (FAIL_ON_MISSING) abort(s)
            else all {
                sessions' = sessions.set(s, Locking({ ...l, held: l.held + 1 })),
                locks' = locks,
                rows' = rows,
            }
        else all {
            available(s, p),
            locks' = locks.set(p, HeldBy(s)),
            sessions' = sessions.set(s, Locking({ ...l, held: l.held + 1 })),
            rows' = rows,
        },
    }

    // 商品ごとに取り置く。取り置きも商品のロックを取る。行がなければ販売可能数 0 で拒否され、バッチごと取り消す
    action reserve(s: str): bool = all {
        reserving(s),
        val l = lockingOf(sessions.get(s))
        val p = l.request[l.reserved]
        if (not(rows.contains(p))) abort(s)
        else all {
            available(s, p),
            locks' = locks.set(p, HeldBy(s)),
            sessions' = sessions.set(s, Locking({ ...l, reserved: l.reserved + 1 })),
            rows' = rows,
        },
    }

    // 取り置きを書いてコミットし、取ったロックをまとめて放す
    action finish(s: str): bool = all {
        canFinish(s),
        sessions' = sessions.set(s, Idle),
        locks' = released(s),
        rows' = rows,
    }

    // 初めての入荷が行を作ってコミットする。作ったばかりの行は誰もロックしていない
    action restock(p: str): bool = all {
        not(rows.contains(p)),
        rows' = rows.union(Set(p)),
        sessions' = sessions,
        locks' = locks,
    }

    action step = {
        nondet s = SESSIONS.oneOf()
        nondet order = ORDERS.oneOf()
        nondet p = PRODUCTS.oneOf()
        any { start(s, order), acquire(s), reserve(s), finish(s), restock(p) }
    }

    // どのセッションもロックを待っていて、互いに相手が放すのを待っている
    val deadlocked = SESSIONS.forall(s => waiting(s))
}
