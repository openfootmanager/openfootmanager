-- V71: A player's disciplinary record (cautions per competition and any ban still to serve).
ALTER TABLE players ADD COLUMN discipline TEXT NOT NULL DEFAULT '{}';
