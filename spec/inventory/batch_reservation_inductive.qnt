// まとめての取り置きを混ぜても、在庫の invariant が何手進めても成り立つことを帰納法で確かめる。
// 初期状態は inventoryInductive と同じなので、確かめるのは
// 「IndInv が成り立つ任意の状態から batchStep で 1 手進めても IndInv が成り立つ」の段だけでよい
module batchReservationInductive {
    import inventory.* from "./inventory"
    import inventoryTest.* from "./inventory_test"
    import batchReservation.* from "./batch_reservation"
    import batchReservationTest.* from "./batch_reservation_test"
    import inventoryInductive.* from "./inventory_inductive"
}
