// 利用者の削除と、その利用者の取り置きが同時に進むときのモデル。
// 削除は、その利用者の取り置き中の取り置きを取り消し、確定済みの取り置きは残す。
// 確定した数量は在庫から引いてあるので、取り消すと在庫の総数が合わなくなる。
// 取り置きは、リクエストを受けて認証する段と、書く段に分かれ、その間に削除が割り込める
module userDeletion {
    // 書く段で、利用者が削除されていないかを確かめ直す方法
    //   0: 確かめ直さない
    //   1: ロックを取らずに読み、その後で書く
    //   2: 利用者ごとのロックを取ってから読み、そのまま書く。削除も同じロックを取るので、書く段と直列になる
    const GUARD: int

    type Status = Reserved | Confirmed | Cancelled
    type Session = Idle | Reserving | Checked(bool) | Confirming(int)

    pure val MAX_RESERVATIONS = 2

    var deleted: bool
    // 削除される利用者の取り置き。ID は作った順
    var reservations: int -> Status
    var session: Session
    // 確定したことのある取り置き
    var confirmed: Set[int]

    action init = all {
        deleted' = false,
        reservations' = Map(),
        session' = Idle,
        confirmed' = Set(),
    }

    pure def checkedDeleted(s: Session): bool = match s {
        | Checked(seen) => seen
        | _ => false
    }

    pure def isChecked(s: Session): bool = match s {
        | Checked(_) => true
        | _ => false
    }

    pure def confirmingOf(s: Session): int = match s {
        | Confirming(id) => id
        | _ => -1
    }

    // リクエストを受ける。トークンで認証できるのは削除されていない利用者だけ
    action startReserve = all {
        session == Idle,
        not(deleted),
        reservations.keys().size() < MAX_RESERVATIONS,
        session' = Reserving,
        deleted' = deleted,
        reservations' = reservations,
        confirmed' = confirmed,
    }

    action startConfirm(id: int): bool = all {
        session == Idle,
        not(deleted),
        reservations.keys().contains(id),
        session' = Confirming(id),
        deleted' = deleted,
        reservations' = reservations,
        confirmed' = confirmed,
    }

    // GUARD = 1 の、ロックを取らずに読む段。読んだ値は書く段まで変わらない
    action check = all {
        GUARD == 1,
        session == Reserving,
        session' = Checked(deleted),
        deleted' = deleted,
        reservations' = reservations,
        confirmed' = confirmed,
    }

    action write = all {
        if (GUARD == 1) isChecked(session) else session == Reserving,
        val rejected =
            if (GUARD == 1) checkedDeleted(session)
            else if (GUARD == 2) deleted
            else false
        all {
            reservations' = if (rejected) reservations else reservations.put(reservations.keys().size(), Reserved),
            session' = Idle,
            deleted' = deleted,
            confirmed' = confirmed,
        },
    }

    // 確定は取り置きの行をロックして状態を確かめるので、削除の取り消しとは直列になる
    action confirm = all {
        val id = confirmingOf(session)
        all {
            id >= 0,
            val ok = reservations.get(id) == Reserved
            all {
                reservations' = if (ok) reservations.set(id, Confirmed) else reservations,
                confirmed' = if (ok) confirmed.union(Set(id)) else confirmed,
            },
            session' = Idle,
            deleted' = deleted,
        },
    }

    // 削除は 1 つのトランザクションで、削除の印と取り置きの取り消しを書く
    action delete = all {
        not(deleted),
        deleted' = true,
        reservations' = reservations.keys().mapBy(id =>
            if (reservations.get(id) == Reserved) Cancelled else reservations.get(id)
        ),
        session' = session,
        confirmed' = confirmed,
    }

    action step = any {
        startReserve,
        nondet id = 0.to(MAX_RESERVATIONS - 1).oneOf()
        startConfirm(id),
        check,
        write,
        confirm,
        delete,
    }

    // 削除された利用者の取り置き中の取り置きが残っている
    val reservedAfterDeletion = deleted and reservations.keys().exists(id => reservations.get(id) == Reserved)
}
