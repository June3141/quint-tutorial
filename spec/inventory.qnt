module inventory {
    type Status = Reserved | Confirmed | Cancelled
    type Reservation = {
        owner: str,
        quantity: int,
        status: Status
    }

    // Rust 実装は在庫を PostgreSQL の BIGINT (i64) に保存できる範囲に制限する。値を変えると MBT で境界の挙動を比べられなくなる
    pure val MAX_STOCK = 2^63 - 1

    var stock: int
    var reservations: int -> Reservation
    var nextId: int

    // inv3 の検査専用で Rust 実装には持たせない。アクション内で更新するため検査用モジュールには移せない
    var restocked: int

    def available: int = stock - reservations.keys()
        .filter(id => reservations.get(id).status == Reserved)
        .fold(
            0, (acc, id) => acc + reservations.get(id).quantity
        )

    action init = all {
        stock' = 0,
        reservations' = Map(),
        nextId' = 0,
        restocked' = 0
    }

    action restock(quantity: int): bool = all {
        quantity > 0,
        reservations' = reservations,
        nextId' = nextId,

        if (stock + quantity <= MAX_STOCK) all {
            stock' = stock + quantity,
            restocked' = restocked + quantity,
        } else all {
            stock' = stock,
            restocked' = restocked,
        }
    }

    // 他人の取り置きは存在しないものとして扱う。持ち主以外に、ID の存在も状態も教えない
    def visibleTo(user: str, id: int): bool =
        reservations.keys().contains(id) and reservations.get(id).owner == user

    action reserve(user: str, quantity: int): bool = all {
        quantity > 0,
        stock' = stock,
        restocked' = restocked,

        if (available >= quantity) all {
            reservations' = reservations.put(
                nextId, {
                    owner: user,
                    quantity: quantity,
                    status: Reserved
                }
            ),
            nextId' = nextId + 1,
        } else all {
            reservations' = reservations,
            nextId' = nextId,
        }
    }

    action confirm(user: str, id: int): bool = all {
        reservations.keys().contains(id),
        nextId' = nextId,
        restocked' = restocked,

        if (visibleTo(user, id) and reservations.get(id).status == Reserved) all {
            reservations' = reservations.setBy(
                id, reservation => {
                    ...reservation,
                    status: Confirmed
                }
            ),
            stock' = stock - reservations.get(id).quantity,
        } else all {
            reservations' = reservations,
            stock' = stock,
        }
    }

    action cancel(user: str, id: int): bool = all {
        reservations.keys().contains(id),
        stock' = stock,
        nextId' = nextId,
        restocked' = restocked,

        if (visibleTo(user, id) and reservations.get(id).status == Reserved) all {
            reservations' = reservations.setBy(
                id, reservation => {
                    ...reservation,
                    status: Cancelled
                }
            )
        } else all {
            reservations' = reservations
        }
    }
}
