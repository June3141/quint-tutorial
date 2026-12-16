module usersTest {
    import users.* from "./users"

    pure val IDS = Set("root", "alice", "bob")
    pure val ROLES = Set(Admin, Member)

    // トークンは利用者ごとに違う。同じだと、1 つのトークンで 2 人に成りすませる
    invariant tokensUnique = users.keys().forall(a => users.keys().forall(b =>
        a == b or users.get(a).token != users.get(b).token
    ))
    invariant tokensIssued = users.keys().forall(id => 0 <= users.get(id).token and users.get(id).token < nextToken)
    // 期限は発行した時刻から TOKEN_TTL 後。時刻は戻らないので、今から TOKEN_TTL より先にはならない
    invariant expiryBounded = users.keys().forall(id => users.get(id).expiresAt <= now + TOKEN_TTL)
    // 管理者が 1 人でもいたら、削除されていない管理者が残る
    invariant adminRemains = users.keys().exists(id => users.get(id).role == Admin) implies activeAdmins.size() > 0
    // 認証で引けた利用者は削除されていない。
    // 期限は認証の後に時刻が進むと過ぎるので、ここでは比べず、tokenExpiresAfterTtlTest で確かめる
    invariant authenticatedIsPresent = authenticated == NOBODY or present(authenticated)

    // まだ発行していないトークン nextToken も選び、認証で拒まれることを探索に含める
    action doCreateAdmin = {
        nondet id = IDS.oneOf()
        createAdmin(id)
    }

    action doRegister = {
        nondet token = 0.to(nextToken).oneOf()
        nondet id = IDS.oneOf()
        nondet role = ROLES.oneOf()
        register(token, id, role)
    }

    action doReissue = {
        nondet token = 0.to(nextToken).oneOf()
        nondet id = IDS.oneOf()
        reissue(token, id)
    }

    action doDelete = {
        nondet token = 0.to(nextToken).oneOf()
        nondet id = IDS.oneOf()
        delete(token, id)
    }

    action doAuthenticate = {
        nondet token = 0.to(nextToken).oneOf()
        authenticate(token)
    }

    // 期限のちょうど手前とちょうどに届くよう、TOKEN_TTL - 1 と TOKEN_TTL を混ぜる
    action doTick = {
        nondet seconds = Set(1, TOKEN_TTL - 1, TOKEN_TTL).oneOf()
        tick(seconds)
    }

    // 探索が削除と、期限切れの後の認証に届くことを確かめる。届かなければ、上の invariant は何も検査していない
    observation someoneDeleted = users.keys().exists(id => users.get(id).deleted)
    observation expiredTokenRejected = outcome == Unauthorized and users.keys().exists(id => users.get(id).expiresAt <= now)
    observation rejectedAsForbidden = outcome == Forbidden
    observation rejectedAsAlreadyExists = outcome == AlreadyExists
    observation rejectedAsNotFound = outcome == NotFound
    observation rejectedAsCannotDeleteSelf = outcome == CannotDeleteSelf
    // LastAdmin は 1 つずつ進む操作では届かない。削除できるのは自分以外の管理者を消す管理者なので、
    // 消される管理者のほかに必ず 1 人残る。互いを同時に消す場合は spec/concurrency/admin_removal.qnt が見る

    action step = any {
        doCreateAdmin,
        doRegister,
        doReissue,
        doDelete,
        doAuthenticate,
        doTick
    }

    run registeredUserAuthenticatesTest =
        init
            .then(createAdmin("root"))
            .then(register(0, "alice", Member))
            .then(authenticate(1))
            .expect(outcome == Ok and authenticated == "alice")

    run memberCannotRegisterTest =
        init
            .then(createAdmin("root"))
            .then(register(0, "alice", Member))
            .then(register(1, "bob", Member))
            .expect(outcome == Forbidden and not(users.keys().contains("bob")))

    run reissueRevokesOldTokenTest =
        init
            .then(createAdmin("root"))
            .then(register(0, "alice", Member))
            .then(reissue(1, "alice"))
            .then(authenticate(1))
            .expect(outcome == Unauthorized)
            .then(authenticate(2))
            .expect(outcome == Ok and authenticated == "alice")

    run memberCannotReissueOthersTokenTest =
        init
            .then(createAdmin("root"))
            .then(register(0, "alice", Member))
            .then(register(0, "bob", Member))
            .then(reissue(1, "bob"))
            .expect(outcome == Forbidden)

    // 権限のない人には、利用者がいないことも NotFound で教えない
    run memberAskingForUnknownUserIsForbiddenTest =
        init
            .then(createAdmin("root"))
            .then(register(0, "alice", Member))
            .then(reissue(1, "bob"))
            .expect(outcome == Forbidden)

    run tokenExpiresAfterTtlTest =
        init
            .then(createAdmin("root"))
            .then(tick(TOKEN_TTL - 1))
            .then(authenticate(0))
            .expect(outcome == Ok)
            .then(tick(1))
            .then(authenticate(0))
            .expect(outcome == Unauthorized)

    // 期限が切れた本人は自分では再発行できないので、管理者が発行し直す
    run adminRenewsExpiredTokenTest =
        init
            .then(createAdmin("root"))
            .then(register(0, "alice", Member))
            .then(tick(TOKEN_TTL - 1))
            .then(reissue(0, "root"))
            .then(tick(1))
            .then(reissue(1, "alice"))
            .expect(outcome == Unauthorized)
            .then(reissue(2, "alice"))
            .then(authenticate(3))
            .expect(outcome == Ok and authenticated == "alice")

    run deletedUserCannotAuthenticateOrComeBackTest =
        init
            .then(createAdmin("root"))
            .then(register(0, "alice", Member))
            .then(delete(0, "alice"))
            .expect(outcome == Ok)
            .then(authenticate(1))
            .expect(outcome == Unauthorized)
            .then(register(0, "alice", Member))
            .expect(outcome == AlreadyExists)
            .then(reissue(0, "alice"))
            .expect(outcome == NotFound)
            .then(delete(0, "alice"))
            .expect(outcome == NotFound)

    run adminCannotDeleteSelfTest =
        init
            .then(createAdmin("root"))
            .then(delete(0, "root"))
            .expect(outcome == CannotDeleteSelf and present("root"))

    // 管理者が 2 人なら、もう一方は消せる。消した後に残った 1 人は、自分を消せないので最後の管理者が残る
    run adminDeletesOtherAdminTest =
        init
            .then(createAdmin("root"))
            .then(register(0, "alice", Admin))
            .then(delete(1, "root"))
            .expect(outcome == Ok and activeAdmins == Set("alice"))
            .then(authenticate(0))
            .expect(outcome == Unauthorized)
}
