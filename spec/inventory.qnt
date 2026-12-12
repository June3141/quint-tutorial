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

module inventoryTest {
    import inventory.*

    pure val USERS = Set("alice", "bob")

    def statusOf(id: int): Status = reservations.get(id).status

    def shipped: int = reservations.keys()
        .filter(id => reservations.get(id).status == Confirmed)
        .fold(
            0, (acc, id) => acc + reservations.get(id).quantity
        )

    invariant inv1 = stock >= 0
    invariant inv2 = available >= 0
    invariant inv3 = restocked == stock + shipped
    invariant inv4 = stock <= MAX_STOCK

    // 探索と MBT が境界や終端状態に届いていることを確かめる。届かなければ、invariant はその状態を検査していない
    observation reachedStockLimit = stock == MAX_STOCK
    observation someoneConfirmed = reservations.keys().exists(id => statusOf(id) == Confirmed)
    observation someoneCancelled = reservations.keys().exists(id => statusOf(id) == Cancelled)

    action doRestock = {
        // MAX_STOCK を混ぜないと上限での拒否がランダム探索と MBT に現れない
        nondet quantity = 1.to(3).union(Set(MAX_STOCK)).oneOf()
        restock(quantity)
    }

    action doReserve = {
        nondet user = USERS.oneOf()
        nondet quantity = 1.to(3).oneOf()
        reserve(user, quantity)
    }

    // 持ち主以外の操作も選ばれるよう、user は id と独立に選ぶ
    action doConfirm = {
        nondet user = USERS.oneOf()
        nondet id = reservations.keys().oneOf()
        confirm(user, id)
    }

    action doCancel = {
        nondet user = USERS.oneOf()
        nondet id = reservations.keys().oneOf()
        cancel(user, id)
    }

    action step = any {
        doRestock,
        doReserve,
        doConfirm,
        doCancel
    }

    run confirmReducesStockTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = 1.to(n).oneOf()

        init
            .then(restock(n))
            .then(reserve("alice", m))
            .expect(
                stock == n
                and available == n - m
                and nextId == 1
            )
            .then(confirm("alice", 0))
            .expect(
                stock == n - m
                and available == n - m
                and nextId == 1
                and statusOf(0) == Confirmed
            )
    }

    run cancelRestoresAvailableTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = 1.to(n).oneOf()

        init
            .then(restock(n))
            .then(reserve("alice", m))
            .expect(
                stock == n
                and available == n - m
                and nextId == 1
            )
            .then(cancel("alice", 0))
            .expect(
                stock == n
                and available == n
                and nextId == 1
                and statusOf(0) == Cancelled
            )
    }

    run reserveOverAvailableIsRejectedTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = (n + 1).to(n + 5).oneOf()

        init
            .then(restock(n))
            .then(reserve("alice", m))
            .expect(
                stock == n
                and available == n
                and nextId == 0
                and reservations.keys().size() == 0
            )
    }

    // 取り置きが 1 件もないと available == stock なので、在庫数と比べる誤りを区別できない。
    // 先に取り置いてから、在庫数以内だが販売可能数を超える数量を試す
    run reserveOverAvailableWithReservationsIsRejectedTest = {
        nondet n = 2.to(10).oneOf()
        nondet m = 1.to(n - 1).oneOf()
        nondet k = (n - m + 1).to(n).oneOf()

        init
            .then(restock(n))
            .then(reserve("alice", m))
            .then(reserve("bob", k))
            .expect(
                stock == n
                and available == n - m
                and nextId == 1
                and reservations.keys().size() == 1
            )
    }

    run restockOverLimitIsRejectedTest = {
        nondet n = 1.to(10).oneOf()

        init
            .then(restock(MAX_STOCK))
            .then(restock(n))
            .expect(
                stock == MAX_STOCK
                and available == MAX_STOCK
                and restocked == MAX_STOCK
            )
    }

    run confirmedCannotChangeTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = 1.to(n).oneOf()

        init
            .then(restock(n))
            .then(reserve("alice", m))
            .then(confirm("alice", 0))
            .expect(
                stock == n - m
                and available == n - m
                and nextId == 1
                and statusOf(0) == Confirmed
            )
            .then(cancel("alice", 0))
            .expect(
                stock == n - m
                and available == n - m
                and nextId == 1
                and statusOf(0) == Confirmed
            )
            .then(confirm("alice", 0))
            .expect(
                stock == n - m
                and available == n - m
                and nextId == 1
                and statusOf(0) == Confirmed
            )
    }

    run cancelledCannotChangeTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = 1.to(n).oneOf()

        init
            .then(restock(n))
            .then(reserve("alice", m))
            .then(cancel("alice", 0))
            .expect(
                stock == n
                and available == n
                and nextId == 1
                and statusOf(0) == Cancelled
            )
            .then(confirm("alice", 0))
            .expect(
                stock == n
                and available == n
                and nextId == 1
                and statusOf(0) == Cancelled
            )
            .then(cancel("alice", 0))
            .expect(
                stock == n
                and available == n
                and nextId == 1
                and statusOf(0) == Cancelled
            )
    }

    run othersCannotTouchReservationTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = 1.to(n).oneOf()

        init
            .then(restock(n))
            .then(reserve("alice", m))
            .then(confirm("bob", 0))
            .expect(
                stock == n
                and available == n - m
                and statusOf(0) == Reserved
            )
            .then(cancel("bob", 0))
            .expect(
                stock == n
                and available == n - m
                and statusOf(0) == Reserved
            )
            .then(confirm("alice", 0))
            .expect(
                stock == n - m
                and statusOf(0) == Confirmed
            )
    }
}
