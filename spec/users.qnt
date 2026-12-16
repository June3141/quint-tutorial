// 利用者とトークンの仕様。操作する人はトークンで決まり、トークンから引けない操作は認証で拒む
module users {
    type Role = Admin | Member

    // 削除した利用者も消さずに残す。ID を再登録させないため
    type User = {
        role: Role,
        // 今使えるトークン。発行の順に 0, 1, 2, ... と番号を振り、実際のトークンの文字列の代わりにする
        token: int,
        expiresAt: int,
        deleted: bool
    }

    // 直前の操作の結果。Rust 実装の Result と 1 対 1 に対応させ、MBT で拒否の理由まで比べる
    type Outcome =
        | Ok
        | Unauthorized
        | Forbidden
        | AlreadyExists
        | NotFound
        | CannotDeleteSelf
        | LastAdmin

    // トークンの有効期間 (秒)。Rust 実装の TOKEN_TTL と同じ値にして、MBT で期限の境界を比べる
    pure val TOKEN_TTL = 90 * 24 * 60 * 60

    // 認証できなかったときの authenticated の値。利用者 ID は空にできないので、どの利用者とも重ならない
    pure val NOBODY = ""

    var users: str -> User
    var nextToken: int
    var now: int
    var outcome: Outcome
    // 直前の認証で引けた利用者。認証以外の操作の後は NOBODY
    var authenticated: str

    // トークンで引ける利用者。トークンは利用者ごとに違うので、引けるのは高々 1 人
    def holders(token: int): Set[str] = users.keys().filter(id => and {
        users.get(id).token == token,
        not(users.get(id).deleted),
        now < users.get(id).expiresAt,
    })

    def isAdmin(actors: Set[str]): bool = actors.exists(id => users.get(id).role == Admin)

    def activeAdmins: Set[str] = users.keys().filter(id => users.get(id).role == Admin and not(users.get(id).deleted))

    def present(id: str): bool = users.keys().contains(id) and not(users.get(id).deleted)

    action init = all {
        users' = Map(),
        nextToken' = 0,
        now' = 0,
        outcome' = Ok,
        authenticated' = NOBODY,
    }

    action reject(o: Outcome): bool = all {
        users' = users,
        nextToken' = nextToken,
        now' = now,
        outcome' = o,
        authenticated' = NOBODY,
    }

    // 新しいトークンを発行して利用者に持たせる。古いトークンはこの時点で使えなくなる
    action issue(id: str, role: Role): bool = all {
        users' = users.put(id, { role: role, token: nextToken, expiresAt: now + TOKEN_TTL, deleted: false }),
        nextToken' = nextToken + 1,
        now' = now,
        outcome' = Ok,
        authenticated' = NOBODY,
    }

    // 認証を通さずに管理者を作る。DB に接続できる運用者だけが使う入口
    action createAdmin(id: str): bool =
        if (users.keys().contains(id)) reject(AlreadyExists)
        else issue(id, Admin)

    // 削除した利用者の ID も登録し直せない。登録し直せると、新しい人が前の人の取り置きを操作できる
    action register(token: int, id: str, role: Role): bool = {
        val actors = holders(token)
        if (actors.size() == 0) reject(Unauthorized)
        else if (not(isAdmin(actors))) reject(Forbidden)
        else if (users.keys().contains(id)) reject(AlreadyExists)
        else issue(id, role)
    }

    // 本人か管理者が再発行できる。権限を先に確かめ、ほかの人には利用者がいるかどうかを教えない
    action reissue(token: int, id: str): bool = {
        val actors = holders(token)
        if (actors.size() == 0) reject(Unauthorized)
        else if (not(actors.contains(id)) and not(isAdmin(actors))) reject(Forbidden)
        else if (not(present(id))) reject(NotFound)
        else issue(id, users.get(id).role)
    }

    // 管理者だけが削除できる。自分を消せると、最後の管理者が自分を消して誰も利用者を登録できなくなる
    action delete(token: int, id: str): bool = {
        val actors = holders(token)
        if (actors.size() == 0) reject(Unauthorized)
        else if (not(isAdmin(actors))) reject(Forbidden)
        else if (actors.contains(id)) reject(CannotDeleteSelf)
        else if (not(present(id))) reject(NotFound)
        else if (activeAdmins == Set(id)) reject(LastAdmin)
        else all {
            users' = users.setBy(id, u => { ...u, deleted: true }),
            nextToken' = nextToken,
            now' = now,
            outcome' = Ok,
            authenticated' = NOBODY,
        }
    }

    action authenticate(token: int): bool = {
        val actors = holders(token)
        if (actors.size() == 0) reject(Unauthorized)
        else all {
            users' = users,
            nextToken' = nextToken,
            now' = now,
            outcome' = Ok,
            authenticated' = actors.fold(NOBODY, (_, id) => id),
        }
    }

    // 時刻だけが進む。API の操作ではないので、直前の操作の結果は変えない
    action tick(seconds: int): bool = all {
        users' = users,
        nextToken' = nextToken,
        now' = now + seconds,
        outcome' = outcome,
        authenticated' = authenticated,
    }
}
