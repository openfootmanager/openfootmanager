-- When the world's yearly work last ran and by whose season, and when the season's figures began
-- (`Game::world_year`), as JSON. `{}` for a save from before it, which works its record out on load.
ALTER TABLE game_meta ADD COLUMN world_year_json TEXT NOT NULL DEFAULT '{}';
