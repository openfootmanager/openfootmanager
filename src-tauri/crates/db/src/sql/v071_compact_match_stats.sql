-- Match statistics without the repetition (#805). Each player row used to spell out its match (the
-- date, the competition, both clubs, the score) and six ids of 36 letters: over 300 MB after three
-- seasons with every match played. A match is now written once, an id once, and the rows are
-- numbers that point at them.
--
-- `id` is the order the rows were recorded in, which saving and loading depend on.
--
-- Nothing is assumed of the old rows. A match is the set of facts a row states about it, so two rows
-- that disagree about one fixture keep a match each, and a row's own club and opponent are stored
-- as they are, whether or not they are the two clubs of the match.

CREATE TABLE match_stat_ids (
    id INTEGER PRIMARY KEY,
    text_id TEXT NOT NULL UNIQUE
);

CREATE TABLE match_stat_matches (
    id INTEGER PRIMARY KEY,
    fixture_id TEXT NOT NULL,
    season INTEGER NOT NULL,
    matchday INTEGER NOT NULL,
    date TEXT NOT NULL,
    competition TEXT NOT NULL,
    home_team INTEGER NOT NULL,
    away_team INTEGER NOT NULL,
    home_goals INTEGER NOT NULL,
    away_goals INTEGER NOT NULL
);
CREATE INDEX idx_match_stat_matches_fixture ON match_stat_matches (fixture_id);

CREATE TABLE match_stat_players (
    id INTEGER PRIMARY KEY,
    match_id INTEGER NOT NULL,
    player INTEGER NOT NULL,
    team INTEGER NOT NULL,
    opponent INTEGER NOT NULL,
    minutes_played INTEGER NOT NULL,
    goals INTEGER NOT NULL,
    assists INTEGER NOT NULL,
    shots INTEGER NOT NULL,
    shots_on_target INTEGER NOT NULL,
    passes_completed INTEGER NOT NULL,
    passes_attempted INTEGER NOT NULL,
    tackles_won INTEGER NOT NULL,
    interceptions INTEGER NOT NULL,
    fouls_committed INTEGER NOT NULL,
    yellow_cards INTEGER NOT NULL,
    red_cards INTEGER NOT NULL,
    rating REAL NOT NULL,
    UNIQUE (match_id, player)
);

CREATE TABLE match_stat_teams (
    id INTEGER PRIMARY KEY,
    match_id INTEGER NOT NULL,
    team INTEGER NOT NULL,
    opponent INTEGER NOT NULL,
    goals_for INTEGER NOT NULL,
    goals_against INTEGER NOT NULL,
    possession_pct INTEGER NOT NULL,
    shots INTEGER NOT NULL,
    shots_on_target INTEGER NOT NULL,
    passes_completed INTEGER NOT NULL,
    passes_attempted INTEGER NOT NULL,
    tackles_won INTEGER NOT NULL,
    interceptions INTEGER NOT NULL,
    fouls_committed INTEGER NOT NULL,
    yellow_cards INTEGER NOT NULL,
    red_cards INTEGER NOT NULL,
    UNIQUE (match_id, team)
);

INSERT INTO match_stat_ids (text_id)
SELECT player_id FROM player_match_stats
UNION SELECT team_id FROM player_match_stats
UNION SELECT opponent_team_id FROM player_match_stats
UNION SELECT home_team_id FROM player_match_stats
UNION SELECT away_team_id FROM player_match_stats
UNION SELECT team_id FROM team_match_stats
UNION SELECT opponent_team_id FROM team_match_stats
UNION SELECT home_team_id FROM team_match_stats
UNION SELECT away_team_id FROM team_match_stats;

-- A team row gives the score from its own side.
INSERT INTO match_stat_matches (
    fixture_id, season, matchday, date, competition, home_team, away_team, home_goals, away_goals)
SELECT facts.fixture_id, facts.season, facts.matchday, facts.date, facts.competition,
       home.id, away.id, facts.home_goals, facts.away_goals
FROM (
    SELECT fixture_id, season, matchday, date, competition, home_team_id, away_team_id,
           home_goals, away_goals
    FROM player_match_stats
    UNION
    SELECT fixture_id, season, matchday, date, competition, home_team_id, away_team_id,
           CASE WHEN team_id = away_team_id THEN goals_against ELSE goals_for END,
           CASE WHEN team_id = away_team_id THEN goals_for ELSE goals_against END
    FROM team_match_stats
) AS facts
JOIN match_stat_ids AS home ON home.text_id = facts.home_team_id
JOIN match_stat_ids AS away ON away.text_id = facts.away_team_id;

-- CROSS JOIN keeps the old table outermost, so its rows are read once and in order.
INSERT INTO match_stat_players (
    id, match_id, player, team, opponent, minutes_played, goals, assists, shots, shots_on_target,
    passes_completed, passes_attempted, tackles_won, interceptions, fouls_committed, yellow_cards,
    red_cards, rating)
SELECT old.rowid, played.id, player.id, team.id, opponent.id, old.minutes_played, old.goals,
       old.assists, old.shots, old.shots_on_target, old.passes_completed, old.passes_attempted,
       old.tackles_won, old.interceptions, old.fouls_committed, old.yellow_cards, old.red_cards,
       old.rating
FROM player_match_stats AS old
CROSS JOIN match_stat_ids AS home ON home.text_id = old.home_team_id
CROSS JOIN match_stat_ids AS away ON away.text_id = old.away_team_id
CROSS JOIN match_stat_matches AS played
    ON played.fixture_id = old.fixture_id AND played.season = old.season
    AND played.matchday = old.matchday AND played.date = old.date
    AND played.competition = old.competition AND played.home_team = home.id
    AND played.away_team = away.id AND played.home_goals = old.home_goals
    AND played.away_goals = old.away_goals
CROSS JOIN match_stat_ids AS player ON player.text_id = old.player_id
CROSS JOIN match_stat_ids AS team ON team.text_id = old.team_id
CROSS JOIN match_stat_ids AS opponent ON opponent.text_id = old.opponent_team_id
ORDER BY old.rowid;

INSERT INTO match_stat_teams (
    id, match_id, team, opponent, goals_for, goals_against, possession_pct, shots, shots_on_target,
    passes_completed, passes_attempted, tackles_won, interceptions, fouls_committed, yellow_cards,
    red_cards)
SELECT old.rowid, played.id, team.id, opponent.id, old.goals_for, old.goals_against,
       old.possession_pct, old.shots, old.shots_on_target, old.passes_completed,
       old.passes_attempted, old.tackles_won, old.interceptions, old.fouls_committed,
       old.yellow_cards, old.red_cards
FROM team_match_stats AS old
CROSS JOIN match_stat_ids AS home ON home.text_id = old.home_team_id
CROSS JOIN match_stat_ids AS away ON away.text_id = old.away_team_id
CROSS JOIN match_stat_matches AS played
    ON played.fixture_id = old.fixture_id AND played.season = old.season
    AND played.matchday = old.matchday AND played.date = old.date
    AND played.competition = old.competition AND played.home_team = home.id
    AND played.away_team = away.id
    AND played.home_goals
        = CASE WHEN old.team_id = old.away_team_id THEN old.goals_against ELSE old.goals_for END
    AND played.away_goals
        = CASE WHEN old.team_id = old.away_team_id THEN old.goals_for ELSE old.goals_against END
CROSS JOIN match_stat_ids AS team ON team.text_id = old.team_id
CROSS JOIN match_stat_ids AS opponent ON opponent.text_id = old.opponent_team_id
ORDER BY old.rowid;

DROP TABLE player_match_stats;
DROP TABLE team_match_stats;

-- No query reads the journal by club, and every payment had to be filed under both.
DROP INDEX IF EXISTS cash_journal_club_date;
DROP INDEX IF EXISTS cash_journal_club_kind;
