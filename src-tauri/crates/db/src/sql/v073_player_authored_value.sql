-- The market value an author set for a player, with what he was worth when the career opened
-- (`Player::authored_value`), as JSON. NULL for a player no author priced, and for every player of
-- a save from before the column.
ALTER TABLE players ADD COLUMN authored_value TEXT;
