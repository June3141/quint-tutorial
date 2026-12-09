module inventory {
    type Status = Reserved | Confirmed | Cancelled
    type Reservation = {
        quantity: int,
        status: Status
    }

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
        stock' = stock + quantity,
        reservations' = reservations,
        nextId' = nextId,
        restocked' = restocked + quantity
    }

    action reserve(quantity: int): bool = all {
        quantity > 0,
        stock' = stock,
        restocked' = restocked,

        if (available >= quantity) all {
            reservations' = reservations.put(
                nextId, {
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

    action confirm(id: int): bool = all {
        reservations.keys().contains(id),
        nextId' = nextId,
        restocked' = restocked,

        if (reservations.get(id).status == Reserved) all {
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

    action cancel(id: int): bool = all {
        reservations.keys().contains(id),
        stock' = stock,
        nextId' = nextId,
        restocked' = restocked,

        if (
            reservations.keys().contains(id) and reservations.get(id).status == Reserved
        ) all {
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

    def statusOf(id: int): Status = reservations.get(id).status

    def shipped: int = reservations.keys()
        .filter(id => reservations.get(id).status == Confirmed)
        .fold(
            0, (acc, id) => acc + reservations.get(id).quantity
        )

    val inv1 = stock >= 0
    val inv2 = available >= 0
    val inv3 = restocked == stock + shipped

    val invariants = inv1 and inv2 and inv3

    action doRestock = {
        nondet quantity = 1.to(3).oneOf()
        restock(quantity)
    }

    action doReserve = {
        nondet quantity = 1.to(3).oneOf()
        reserve(quantity)
    }

    action doConfirm = {
        nondet id = reservations.keys().oneOf()
        confirm(id)
    }

    action doCancel = {
        nondet id = reservations.keys().oneOf()
        cancel(id)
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
            .then(reserve(m))
            .expect(
                stock == n
                and available == n - m
                and nextId == 1
            )
            .then(confirm(0))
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
            .then(reserve(m))
            .expect(
                stock == n
                and available == n - m
                and nextId == 1
            )
            .then(cancel(0))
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
            .then(reserve(m))
            .expect(
                stock == n
                and available == n
                and nextId == 0
                and reservations.keys().size() == 0
            )
    }

    run confirmedCannotChangeTest = {
        nondet n = 1.to(10).oneOf()
        nondet m = 1.to(n).oneOf()

        init
            .then(restock(n))
            .then(reserve(m))
            .then(confirm(0))
            .expect(
                stock == n - m
                and available == n - m
                and nextId == 1
                and statusOf(0) == Confirmed
            )
            .then(cancel(0))
            .expect(
                stock == n - m
                and available == n - m
                and nextId == 1
                and statusOf(0) == Confirmed
            )
            .then(confirm(0))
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
            .then(reserve(m))
            .then(cancel(0))
            .expect(
                stock == n
                and available == n
                and nextId == 1
                and statusOf(0) == Cancelled
            )
            .then(confirm(0))
            .expect(
                stock == n
                and available == n
                and nextId == 1
                and statusOf(0) == Cancelled
            )
            .then(cancel(0))
            .expect(
                stock == n
                and available == n
                and nextId == 1
                and statusOf(0) == Cancelled
            )
    }
}
