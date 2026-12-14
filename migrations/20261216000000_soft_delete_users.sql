-- 利用者の行は消さずに印を付ける。取り置きの owner が参照し続けるので行は消せず、
-- ID を空けると、同じ ID で登録した別人が前の人の取り置きを確定・取り消しできてしまう
ALTER TABLE users ADD COLUMN deleted_at TIMESTAMPTZ;
