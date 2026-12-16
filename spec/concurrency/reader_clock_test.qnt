// 実装の構成: 照会の最初の文で時刻を読む
module readerClockTest {
    import readerClock(CLOCK_FIRST = true).* from "./reader_clock"

    invariant answersSomeRealState = not(phantomExpired)

    // 期限切れと答える場合に届いていることを確かめる。届かなければ invariant は空振りしている
    observation answeredExpired = reader == Answered(Expired)

    run expiredAfterSnapshotStaysReservedTest =
        init
            .then(firstStatement)
            .then(confirm)
            .then(tick)
            .then(tick)
            .then(laterStatement)
            .expect(reader == Answered(Reserved))
}

// スナップショットを決めた後に時刻を読むと、その間の確定は見えないのに、期限は過ぎて見える
module readerClockAfterSnapshot {
    import readerClock(CLOCK_FIRST = false).* from "./reader_clock"

    observation phantom = phantomExpired

    run confirmedReservationLooksExpiredTest =
        init
            .then(firstStatement)
            .then(confirm)
            .then(tick)
            .then(tick)
            .then(laterStatement)
            .expect(phantomExpired)
}
