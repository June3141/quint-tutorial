module inventory {
    type Status = Reserved | Confirmed | Cancelled
    type Reservation = {
        owner: str,
        quantity: int,
        status: Status
    }

    // 直前の操作の結果。Rust 実装の Result と 1 対 1 に対応させ、MBT で状態だけでなく拒否の理由まで比べる
    type Outcome =
        | Ok
        | InvalidQuantity
        | NotFound
        | NotReserved
        | AvailableShortage
        | StockLimitExceeded

    // Rust 実装は在庫を PostgreSQL の BIGINT (i64) に保存できる範囲に制限する。値を変えると MBT で境界の挙動を比べられなくなる
    pure val MAX_STOCK = 2^63 - 1

    var stock: int
    var reservations: int -> Reservation
    var nextId: int
    var outcome: Outcome

    // inv3 の検査専用で Rust 実装には持たせない。アクション内で更新するため検査用モジュールには移せない
    var restocked: int

    def available: int = stock - reservations.keys()
        .filter(id => reservations.get(id).status == Reserved)
        .fold(
            0, (acc, id) => acc + reservations.get(id).quantity
        )

    // 他人の取り置きは存在しないものとして扱う。持ち主以外に、ID の存在も状態も教えない
    def visibleTo(user: str, id: int): bool =
        reservations.keys().contains(id) and reservations.get(id).owner == user

    action init = all {
        stock' = 0,
        reservations' = Map(),
        nextId' = 0,
        restocked' = 0,
        outcome' = Ok,
    }

    // 状態を変えずに、理由を付けて拒否する
    action reject(reason: Outcome): bool = all {
        stock' = stock,
        reservations' = reservations,
        nextId' = nextId,
        restocked' = restocked,
        outcome' = reason,
    }

    // 拒否の理由を調べる順番は Rust 実装と同じにする。複数の理由に当てはまるとき、どれを返すかも仕様の一部
    action restock(quantity: int): bool =
        if (quantity <= 0) reject(InvalidQuantity)
        else if (stock + quantity > MAX_STOCK) reject(StockLimitExceeded)
        else all {
            stock' = stock + quantity,
            reservations' = reservations,
            nextId' = nextId,
            restocked' = restocked + quantity,
            outcome' = Ok,
        }

    action reserve(user: str, quantity: int): bool =
        if (quantity <= 0) reject(InvalidQuantity)
        else if (quantity > available) reject(AvailableShortage)
        else all {
            stock' = stock,
            reservations' = reservations.put(
                nextId, {
                    owner: user,
                    quantity: quantity,
                    status: Reserved
                }
            ),
            nextId' = nextId + 1,
            restocked' = restocked,
            outcome' = Ok,
        }

    action confirm(user: str, id: int): bool =
        if (not(visibleTo(user, id))) reject(NotFound)
        else if (reservations.get(id).status != Reserved) reject(NotReserved)
        else all {
            stock' = stock - reservations.get(id).quantity,
            reservations' = reservations.setBy(
                id, reservation => {
                    ...reservation,
                    status: Confirmed
                }
            ),
            nextId' = nextId,
            restocked' = restocked,
            outcome' = Ok,
        }

    action cancel(user: str, id: int): bool =
        if (not(visibleTo(user, id))) reject(NotFound)
        else if (reservations.get(id).status != Reserved) reject(NotReserved)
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
        }
}
