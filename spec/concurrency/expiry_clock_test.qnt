// 実装の構成: 商品の行のロックを取った後に、DB の時計を読む
module expiryClockTest {
    import expiryClock(CLOCK_AFTER_LOCK = true).* from "./expiry_clock"

    invariant clockAfterLockPreventsDoubleUse = not(doubleUse)

    // 探索が、期限切れで戻った在庫を bob が取り置く状態に届いていることを確かめる
    observation bobGotExpiredStock = bobReserved
    observation aliceConfirmedInTime = aliceConfirmed

    run staleStartDoesNotConfirmTest =
        init
            .then(tick)
            .then(begin("alice"))
            .then(tick)
            .then(begin("bob"))
            .then(acquire("bob"))
            .then(commit("bob"))
            .then(acquire("alice"))
            .then(commit("alice"))
            .expect(bobReserved and not(aliceConfirmed))
}

// トランザクションの開始時の時刻で判定すると、期限の 1 秒前に始めた確定が、
// 期限切れとして bob に渡った在庫をもう一度使う
module expiryClockAtStart {
    import expiryClock(CLOCK_AFTER_LOCK = false).* from "./expiry_clock"

    observation doubleUsed = doubleUse

    run staleStartConfirmsExpiredTest =
        init
            .then(tick)
            .then(begin("alice"))
            .then(tick)
            .then(begin("bob"))
            .then(acquire("bob"))
            .then(commit("bob"))
            .then(acquire("alice"))
            .then(commit("alice"))
            .expect(doubleUse)
}
