// 実装の構成: 書く段で利用者の行をロックして、削除されていないかを確かめ直す
module userDeletionTest {
    import userDeletion(GUARD = 2).* from "./user_deletion"

    invariant noReservedAfterDeletion = not(reservedAfterDeletion)
    invariant confirmedStay = confirmed.forall(id => reservations.get(id) == Confirmed)

    // 削除が、認証を済ませた取り置きの最中に割り込む状態に届いていることを確かめる
    observation deletedWhileReserving = deleted and session == Reserving
    observation deletedWhileConfirming = deleted and confirmingOf(session) >= 0
    observation confirmedThenDeleted = deleted and confirmed.size() > 0

    run deletedWhileReservingIsRejectedTest =
        init
            .then(startReserve)
            .then(delete)
            .then(write)
            .expect(reservations == Map())

    run deletionCancelsReservedTest =
        init
            .then(startReserve)
            .then(write)
            .then(delete)
            .expect(reservations == Map(0 -> Cancelled))

    run deletionKeepsConfirmedTest =
        init
            .then(startReserve)
            .then(write)
            .then(startConfirm(0))
            .then(confirm)
            .then(delete)
            .expect(reservations == Map(0 -> Confirmed))

    run confirmAfterDeletionIsRejectedTest =
        init
            .then(startReserve)
            .then(write)
            .then(startConfirm(0))
            .then(delete)
            .then(confirm)
            .expect(reservations == Map(0 -> Cancelled) and confirmed == Set())
}

// 確かめ直さないと、削除の取り消しの後に書いた取り置きが残る
module userDeletionUnchecked {
    import userDeletion(GUARD = 0).* from "./user_deletion"

    observation leftReserved = reservedAfterDeletion

    run reservationAfterDeletionStaysTest =
        init
            .then(startReserve)
            .then(delete)
            .then(write)
            .expect(reservedAfterDeletion)
}

// ロックを取らずに読むと、読んでから書くまでの間に削除が割り込む
module userDeletionUnlockedCheck {
    import userDeletion(GUARD = 1).* from "./user_deletion"

    observation leftReserved = reservedAfterDeletion

    run staleCheckLeavesReservationTest =
        init
            .then(startReserve)
            .then(check)
            .then(delete)
            .then(write)
            .expect(reservedAfterDeletion)
}
