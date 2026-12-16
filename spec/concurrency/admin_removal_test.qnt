// 実装の構成: 書く段で管理者の行をロックしてから数える
module adminRemovalTest {
    import adminRemoval(GUARD = 2).* from "./admin_removal"

    invariant someAdminRemains = not(noAdmin)

    // 2 人が互いを消そうとして、両方が書く段に進む状態に届いていることを確かめる
    observation bothDeleting = ADMINS.forall(a => not(isIdle(sessions.get(a))))

    run mutualDeletionKeepsOneAdminTest =
        init
            .then(check("A", "B"))
            .then(check("B", "A"))
            .then(write("A"))
            .then(write("B"))
            .expect(admins == Set("A"))
}

// 確かめないと、2 人が互いを消して管理者がいなくなる
module adminRemovalUnguarded {
    import adminRemoval(GUARD = 0).* from "./admin_removal"

    observation noAdminLeft = noAdmin

    run mutualDeletionRemovesEveryAdminTest =
        init
            .then(check("A", "B"))
            .then(check("B", "A"))
            .then(write("A"))
            .then(write("B"))
            .expect(noAdmin)
}

// ロックを取らずに数えても、互いの削除の前に 2 人と数えるので、両方が通る
module adminRemovalUnlockedCount {
    import adminRemoval(GUARD = 1).* from "./admin_removal"

    observation noAdminLeft = noAdmin

    run staleCountRemovesEveryAdminTest =
        init
            .then(check("A", "B"))
            .then(check("B", "A"))
            .then(write("A"))
            .then(write("B"))
            .expect(noAdmin)
}
