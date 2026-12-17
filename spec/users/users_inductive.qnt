// 利用者の invariant が、何手進めても成り立つことを帰納法で確かめる。
//   1. 初期状態で IndInv が成り立つ
//   2. IndInv が成り立つ任意の状態から 1 手進めても IndInv が成り立つ
// 作り方は spec/inventory/inventory_inductive.qnt と同じで、任意の状態を作る側と確かめる側を分ける
module usersInductive {
    import users.* from "./users"
    import usersTest.* from "./users_test"

    pure val OUTCOMES = Set(Ok, Unauthorized, Forbidden, AlreadyExists, NotFound, CannotDeleteSelf, LastAdmin)

    // 確かめる側: 変数の形。状態を作らないので、範囲の上限は持たない
    def Shape = and {
        users.keys().subseteq(IDS),
        nextToken >= 0,
        now >= 0,
    }

    def Invariants = and { tokensUnique, tokensIssued, expiryBounded, adminRemains, authenticatedIsPresent }

    // 補強の性質を足さなくても、usersTest の invariant だけで帰納的になる
    def IndInv = and { Shape, Invariants }

    // 作る側: Shape を満たす状態を漏れなく作る。範囲が無限の項目は、項目ごとの関数を選んでから組み立てる
    def StateSpace = and {
        nextToken.in(Int),
        now.in(Int),
        outcome.in(OUTCOMES),
        authenticated.in(IDS.union(Set(NOBODY))),
        IDS.powerset().exists(ids =>
        ids.setOfMaps(ROLES).exists(roles =>
        ids.setOfMaps(Int).exists(tokens =>
        ids.setOfMaps(Int).exists(expiries =>
        ids.setOfMaps(Bool).exists(deleted =>
            users == ids.mapBy(id => {
                role: roles.get(id),
                token: tokens.get(id),
                expiresAt: expiries.get(id),
                deleted: deleted.get(id),
            })
        ))))),
    }

    action AnyIndInvState = and { StateSpace, IndInv }
}
