module inventory {
    type Status = Reserved | Confirmed | Cancelled
    type Reservation = {
        owner: str,
        product: str,
        quantity: int,
        status: Status,
        expiresAt: int
    }

    // 直前の操作の結果。Rust 実装の Result と 1 対 1 に対応させ、MBT で状態だけでなく拒否の理由まで比べる
    type Outcome =
        | Ok
        | InvalidQuantity
        | NotFound
        | NotReserved
        | AvailableShortage
        | StockLimitExceeded
        | Expired

    // Rust 実装は在庫を PostgreSQL の BIGINT (i64) に保存できる範囲に制限する。値を変えると MBT で境界の挙動を比べられなくなる
    pure val MAX_STOCK = 2^63 - 1

    // 取り置きの有効期間 (秒)。Rust 実装の RESERVATION_TTL と同じ値にして、MBT で期限の境界を比べる
    pure val TTL = 900

    // 一度でも入荷した商品だけがキーを持つ。入荷したことのない商品の在庫は 0 として扱う
    var stock: str -> int
    var reservations: int -> Reservation
    var nextId: int
    var outcome: Outcome
    // 現在の時刻 (秒)。期限切れは状態を書き換えず、この時刻と期限の比較で決まる
    var now: int

    // inv3 の検査専用で Rust 実装には持たせない。アクション内で更新するため検査用モジュールには移せない
    var restocked: str -> int

    def stockOf(product: str): int =
        if (stock.keys().contains(product)) stock.get(product) else 0

    def restockedOf(product: str): int =
        if (restocked.keys().contains(product)) restocked.get(product) else 0

    // 取り置き中で、まだ期限が来ていない。期限切れの取り置きは、誰も操作しなくても販売可能数に戻る
    def active(id: int): bool =
        reservations.get(id).status == Reserved and now < reservations.get(id).expiresAt

    def available(product: str): int = stockOf(product) - reservations.keys()
        .filter(id => reservations.get(id).product == product and active(id))
        .fold(
            0, (acc, id) => acc + reservations.get(id).quantity
        )

    // 他人の取り置きは存在しないものとして扱う。持ち主以外に、ID の存在も状態も教えない
    def visibleTo(user: str, id: int): bool =
        reservations.keys().contains(id) and reservations.get(id).owner == user

    action init = all {
        stock' = Map(),
        reservations' = Map(),
        nextId' = 0,
        restocked' = Map(),
        outcome' = Ok,
        now' = 0,
    }

    // 状態を変えずに、理由を付けて拒否する
    action reject(reason: Outcome): bool = all {
        stock' = stock,
        reservations' = reservations,
        nextId' = nextId,
        restocked' = restocked,
        outcome' = reason,
        now' = now,
    }

    // 拒否の理由を調べる順番は Rust 実装と同じにする。複数の理由に当てはまるとき、どれを返すかも仕様の一部
    // 在庫の上限は商品ごと。拒否した入荷では、商品のキーも作らない
    action restock(product: str, quantity: int): bool =
        if (quantity <= 0) reject(InvalidQuantity)
        else if (stockOf(product) + quantity > MAX_STOCK) reject(StockLimitExceeded)
        else all {
            stock' = stock.put(product, stockOf(product) + quantity),
            reservations' = reservations,
            nextId' = nextId,
            restocked' = restocked.put(product, restockedOf(product) + quantity),
            outcome' = Ok,
            now' = now,
        }

    // 入荷したことのない商品は販売可能数 0 なので、AvailableShortage で拒否する
    action reserve(user: str, product: str, quantity: int): bool =
        if (quantity <= 0) reject(InvalidQuantity)
        else if (quantity > available(product)) reject(AvailableShortage)
        else all {
            stock' = stock,
            reservations' = reservations.put(
                nextId, {
                    owner: user,
                    product: product,
                    quantity: quantity,
                    status: Reserved,
                    expiresAt: now + TTL
                }
            ),
            nextId' = nextId + 1,
            restocked' = restocked,
            outcome' = Ok,
            now' = now,
        }

    action confirm(user: str, id: int): bool =
        if (not(visibleTo(user, id))) reject(NotFound)
        else if (reservations.get(id).status != Reserved) reject(NotReserved)
        else if (now >= reservations.get(id).expiresAt) reject(Expired)
        else all {
            stock' = stock.setBy(reservations.get(id).product, s => s - reservations.get(id).quantity),
            reservations' = reservations.setBy(
                id, reservation => {
                    ...reservation,
                    status: Confirmed
                }
            ),
            nextId' = nextId,
            restocked' = restocked,
            outcome' = Ok,
            now' = now,
        }

    action cancel(user: str, id: int): bool =
        if (not(visibleTo(user, id))) reject(NotFound)
        else if (reservations.get(id).status != Reserved) reject(NotReserved)
        else if (now >= reservations.get(id).expiresAt) reject(Expired)
        else all {
            stock' = stock,
            reservations' = reservations.setBy(
                id, reservation => {
                    ...reservation,
                    status: Cancelled
                }
            ),
            nextId' = nextId,
            restocked' = restocked,
            outcome' = Ok,
            now' = now,
        }

    // 時刻だけが進む。API の操作ではないので、直前の操作の結果は変えない
    action tick(seconds: int): bool = all {
        stock' = stock,
        reservations' = reservations,
        nextId' = nextId,
        restocked' = restocked,
        outcome' = outcome,
        now' = now + seconds,
    }
}
