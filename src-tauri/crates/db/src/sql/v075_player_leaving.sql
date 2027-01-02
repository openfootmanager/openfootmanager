-- Whether a player may never leave the game for being unwanted (`Player::protected_from_leaving`).
-- 1 for every row already here: which of them an author made is not known any more.
ALTER TABLE players ADD COLUMN protected_from_leaving INTEGER NOT NULL DEFAULT 1;
-- The day a player who never had a club has been without one since (`Player::free_since`). NULL for
-- everyone whose own history says it.
ALTER TABLE players ADD COLUMN free_since TEXT;
