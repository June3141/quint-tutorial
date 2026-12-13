// 期限の判定に使う時刻を、いつ読むかのモデル。
// 在庫 1 の商品に alice の取り置きがあり、alice の確定と bob の取り置きが同じ商品のロックを取り合う。
// 時刻をロックの前に読むと、ロックを待つ間に期限が過ぎても、古い時刻のまま確定できる
module expiryClock {
    // true なら、ロックを取った後に時刻を読む。false なら、トランザクションの開始時に読む
    const CLOCK_AFTER_LOCK: bool

    // alice の取り置きの期限。時刻はこの前後だけを見ればよいので、小さい値にする
    pure val EXPIRES_AT = 2
    pure val MAX_TIME = 4
    pure val SESSIONS = Set("alice", "bob")

    type Session = Idle | Waiting(int) | Locked(int) | Done
    type Lock = Free | HeldBy(str)

    var now: int
    var lock: Lock
    var sessions: str -> Session
    var aliceConfirmed: bool
    var bobReserved: bool

    // 判定に使う時刻。Waiting と Locked が持つのは、そのセッションが読んだ時刻
    pure def clockOf(s: Session): int = match s {
        | Waiting(c) => c
        | Locked(c) => c
        | Idle => -1
        | Done => -1
    }

    pure def isWaiting(s: Session): bool = match s {
        | Waiting(_) => true
        | _ => false
    }

    pure def isLocked(s: Session): bool = match s {
        | Locked(_) => true
        | _ => false
    }

    // alice の取り置きが、時刻 clock の時点で在庫を押さえているか
    def aliceHolds(clock: int): bool = not(aliceConfirmed) and clock < EXPIRES_AT

    action init = all {
        now' = 0,
        lock' = Free,
        sessions' = SESSIONS.mapBy(s => Idle),
        aliceConfirmed' = false,
        bobReserved' = false,
    }

    action tick = all {
        now < MAX_TIME,
        now' = now + 1,
        lock' = lock,
        sessions' = sessions,
        aliceConfirmed' = aliceConfirmed,
        bobReserved' = bobReserved,
    }

    // トランザクションを始める。この時点の時刻を覚えておく
    action begin(s: str): bool = all {
        sessions.get(s) == Idle,
        sessions' = sessions.set(s, Waiting(now)),
        now' = now,
        lock' = lock,
        aliceConfirmed' = aliceConfirmed,
        bobReserved' = bobReserved,
    }

    action acquire(s: str): bool = all {
        isWaiting(sessions.get(s)),
        lock == Free,
        val clock = if (CLOCK_AFTER_LOCK) now else clockOf(sessions.get(s))
        sessions' = sessions.set(s, Locked(clock)),
        lock' = HeldBy(s),
        now' = now,
        aliceConfirmed' = aliceConfirmed,
        bobReserved' = bobReserved,
    }

    // 覚えた時刻で判定して書き、ロックを放す。alice は期限内なら確定し、bob は販売可能数が残っていれば取り置く
    action commit(s: str): bool = all {
        isLocked(sessions.get(s)),
        val clock = clockOf(sessions.get(s))
        all {
            aliceConfirmed' = if (s == "alice" and aliceHolds(clock)) true else aliceConfirmed,
            bobReserved' = if (s == "bob" and not(aliceHolds(clock)) and not(aliceConfirmed)) true else bobReserved,
        },
        sessions' = sessions.set(s, Done),
        lock' = Free,
        now' = now,
    }

    action step = {
        nondet s = SESSIONS.oneOf()
        any { tick, begin(s), acquire(s), commit(s) }
    }

    // 在庫 1 を、確定した alice と取り置いた bob の 2 人が使っている
    val doubleUse = aliceConfirmed and bobReserved
}
