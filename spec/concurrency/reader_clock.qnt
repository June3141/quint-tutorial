// 照会が期限の判定に使う時刻を、スナップショットの前と後のどちらで読むかのモデル。
// 照会は REPEATABLE READ で、最初の文の時点のスナップショットを読む。
// alice の取り置きは、期限の前に確定するか、期限が過ぎて期限切れになるかのどちらかで、両方にはならない
module readerClock {
    // true なら、照会の最初の文で時刻を読む。false なら、スナップショットを決めた後で読む
    const CLOCK_FIRST: bool

    pure val EXPIRES_AT = 2
    pure val MAX_TIME = 4

    type View = Reserved | Confirmed | Expired
    type Reader = NotStarted | Started({ snapshotConfirmed: bool, clock: int }) | Answered(View)

    var now: int
    var aliceConfirmed: bool
    var reader: Reader

    pure def viewOf(snapshotConfirmed: bool, clock: int): View =
        if (snapshotConfirmed) Confirmed
        else if (clock >= EXPIRES_AT) Expired
        else Reserved

    action init = all {
        now' = 0,
        aliceConfirmed' = false,
        reader' = NotStarted,
    }

    action tick = all {
        now < MAX_TIME,
        now' = now + 1,
        aliceConfirmed' = aliceConfirmed,
        reader' = reader,
    }

    // 確定はロックの後に読んだ時刻で判定するので、期限の前にしか通らない (expiry_clock.qnt)
    action confirm = all {
        not(aliceConfirmed),
        now < EXPIRES_AT,
        aliceConfirmed' = true,
        now' = now,
        reader' = reader,
    }

    // 最初の文。ここでスナップショットが決まる。時刻を先に読むなら、同じ文で読む
    action firstStatement = all {
        reader == NotStarted,
        reader' = Started({ snapshotConfirmed: aliceConfirmed, clock: now }),
        now' = now,
        aliceConfirmed' = aliceConfirmed,
    }

    pure def startedOf(r: Reader): { snapshotConfirmed: bool, clock: int } = match r {
        | Started(st) => st
        | _ => { snapshotConfirmed: false, clock: -1 }
    }

    // 後の文。時刻を後で読むなら、ここで読む。スナップショットは最初の文のまま
    action laterStatement = all {
        startedOf(reader).clock >= 0,
        val r = startedOf(reader)
        val clock = if (CLOCK_FIRST) r.clock else now
        reader' = Answered(viewOf(r.snapshotConfirmed, clock)),
        now' = now,
        aliceConfirmed' = aliceConfirmed,
    }

    action step = any { tick, confirm, firstStatement, laterStatement }

    // 確定した取り置きを、期限切れと答えた。どの時点にもなかった状態である
    val phantomExpired = reader == Answered(Expired) and aliceConfirmed
}
