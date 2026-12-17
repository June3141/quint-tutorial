// まとめての取り置き。1 件ずつの reserve と同じ判定を、書かれた順に当てる。
// どれかが拒否されたら何も変えず、その理由を返す。全部通ったときだけ、書かれた順に ID を振って取り置く
module batchReservation {
    import inventory.* from "./inventory"

    type Item = { product: str, quantity: int }

    // 要素を順に当てる途中の状態。outcome が Ok でなくなったら、残りの要素は見ない
    type Progress = { reservations: int -> Reservation, nextId: int, outcome: Outcome }

    // available と同じ計算を、途中の取り置きに対して行う。
    // 同じ商品を 2 回書くと、2 つ目は 1 つ目を取り置いた後の販売可能数と比べる
    def availableIn(rs: int -> Reservation, product: str): int = stockOf(product) - rs.keys()
        .filter(id => rs.get(id).product == product and rs.get(id).status == Reserved and now < rs.get(id).expiresAt)
        .fold(0, (acc, id) => acc + rs.get(id).quantity)

    def applyItem(user: str, p: Progress, it: Item): Progress =
        if (p.outcome != Ok) p
        else if (it.quantity > availableIn(p.reservations, it.product)) { ...p, outcome: AvailableShortage }
        else {
            reservations: p.reservations.put(p.nextId, {
                owner: user,
                product: it.product,
                quantity: it.quantity,
                status: Reserved,
                expiresAt: now + TTL
            }),
            nextId: p.nextId + 1,
            outcome: Ok,
        }

    // 数量の誤りは、どの要素の在庫も見る前に拒む。在庫不足より後に回すと、
    // 同じ誤りでもほかの要素の在庫しだいで理由が変わる。1 件ずつの reserve と同じ順である
    action reserveBatch(user: str, items: List[Item]): bool =
        if (items.length() == 0 or items.foldl(false, (bad, it) => bad or it.quantity <= 0)) reject(InvalidQuantity)
        else {
            val result = items.foldl(
                { reservations: reservations, nextId: nextId, outcome: Ok },
                (p, it) => applyItem(user, p, it)
            )
            if (result.outcome != Ok) reject(result.outcome)
            else all {
                stock' = stock,
                reservations' = result.reservations,
                nextId' = result.nextId,
                restocked' = restocked,
                outcome' = Ok,
                now' = now,
            }
        }
}
