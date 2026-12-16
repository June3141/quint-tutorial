// 管理者が別の管理者を消すときに、最後の 1 人まで消えてしまわないかを見るモデル。
// 削除は、リクエストを受けて確かめる段 (check) と、書く段 (write) に分かれ、その間に別の削除が割り込める。
// 管理者が 0 人になると、HTTP からは利用者を登録できなくなる
module adminRemoval {
    // 最後の管理者を消さないための確かめ方
    //   0: 確かめない
    //   1: 確かめる段で、ロックを取らずに管理者の数を数える
    //   2: 書く段で、管理者の行をロックしてから数え、そのまま書く
    const GUARD: int

    type Session = Idle | Deleting({ target: str, adminsSeen: int })

    pure val ADMINS = Set("A", "B")

    // 消されていない管理者
    var admins: Set[str]
    // 削除を頼んだ管理者ごとの進み具合
    var sessions: str -> Session

    pure def isIdle(s: Session): bool = match s {
        | Idle => true
        | Deleting(_) => false
    }

    action init = all {
        admins' = ADMINS,
        sessions' = ADMINS.mapBy(a => Idle),
    }

    // リクエストを受ける。トークンで認証できるのは消されていない管理者だけで、自分は消せない
    action check(actor: str, target: str): bool = all {
        isIdle(sessions.get(actor)),
        admins.contains(actor),
        actor != target,
        admins.contains(target),
        sessions' = sessions.set(actor, Deleting({ target: target, adminsSeen: admins.size() })),
        admins' = admins,
    }

    pure def deletingOf(s: Session): { target: str, adminsSeen: int } = match s {
        | Deleting(d) => d
        | Idle => { target: "", adminsSeen: 0 }
    }

    // 書く。GUARD = 2 では、ロックで書く段どうしが直列になるので、確かめた数が書くまで変わらない
    action write(actor: str): bool = all {
        not(isIdle(sessions.get(actor))),
        val d = deletingOf(sessions.get(actor))
        val lastAdmin =
            if (GUARD == 1) d.adminsSeen <= 1
            else if (GUARD == 2) admins.size() <= 1
            else false
        all {
            sessions' = sessions.set(actor, Idle),
            admins' = if (lastAdmin) admins else admins.exclude(Set(d.target)),
        },
    }

    action step = {
        nondet actor = ADMINS.oneOf()
        nondet target = ADMINS.oneOf()
        any { check(actor, target), write(actor) }
    }

    val noAdmin = admins.size() == 0
}
