// 複数の商品をまとめて取り置くとき、商品の行のロックを 1 つずつ順に取るモデル。
// 取り置きの中身は扱わず、ロックを取る順番だけを見る。ロックは全部取り終えてから、まとめて放す
module lockOrder {
    // true なら、商品を名前の順に並べ替えてからロックを取る。false なら、リクエストに書かれた順に取る
    const SORTED: bool

    type Session = Idle | Locking({ order: List[str], held: int })

    type Lock = Free | HeldBy(str)

    pure val PRODUCTS = Set("A", "B")
    pure val SESSIONS = Set("S1", "S2")
    // リクエストに書かれうる商品の順番
    pure val ORDERS = Set(["A", "B"], ["B", "A"])

    pure def sorted(order: List[str]): List[str] = if (SORTED) ["A", "B"] else order

    var sessions: str -> Session
    var locks: str -> Lock

    pure def lockingOf(s: Session): { order: List[str], held: int } = match s {
        | Locking(l) => l
        | Idle => { order: [], held: 0 }
    }

    pure def isLocking(s: Session): bool = match s {
        | Locking(_) => true
        | Idle => false
    }

    // 次に取るロックが空いているか
    def canAcquire(s: str): bool = {
        val l = lockingOf(sessions.get(s))
        isLocking(sessions.get(s)) and l.held < l.order.length() and locks.get(l.order[l.held]) == Free
    }

    def canFinish(s: str): bool = {
        val l = lockingOf(sessions.get(s))
        isLocking(sessions.get(s)) and l.held == l.order.length()
    }

    action init = all {
        sessions' = SESSIONS.mapBy(s => Idle),
        locks' = PRODUCTS.mapBy(p => Free),
    }

    action start(s: str, order: List[str]): bool = all {
        not(isLocking(sessions.get(s))),
        sessions' = sessions.set(s, Locking({ order: sorted(order), held: 0 })),
        locks' = locks,
    }

    action acquire(s: str): bool = all {
        canAcquire(s),
        val l = lockingOf(sessions.get(s))
        all {
            locks' = locks.set(l.order[l.held], HeldBy(s)),
            sessions' = sessions.set(s, Locking({ ...l, held: l.held + 1 })),
        },
    }

    // 取り置きを書いてコミットし、取ったロックをまとめて放す
    action finish(s: str): bool = all {
        canFinish(s),
        sessions' = sessions.set(s, Idle),
        locks' = locks.keys().mapBy(p => if (locks.get(p) == HeldBy(s)) Free else locks.get(p)),
    }

    action step = {
        nondet s = SESSIONS.oneOf()
        nondet order = ORDERS.oneOf()
        any { start(s, order), acquire(s), finish(s) }
    }

    // ロックを待っているセッションがいるのに、どのセッションも先に進めない
    val deadlocked = and {
        SESSIONS.exists(s => isLocking(sessions.get(s))),
        SESSIONS.forall(s => not(canAcquire(s)) and not(canFinish(s))),
        SESSIONS.forall(s => isLocking(sessions.get(s))),
    }
}
