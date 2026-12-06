-- Seed only a new blank installation; never replace an assigned header.
CREATE TRIGGER legura_seed_blank_home_menu AFTER INSERT ON legura_installation
WHEN NEW.starter = 'blank'
  AND NOT EXISTS (SELECT 1 FROM legura_menu_locations WHERE location = 'header' AND menu_id IS NOT NULL)
BEGIN
  INSERT INTO legura_menus (id, name) VALUES ('00000000-0000-4000-8000-000000000002', 'Main menu');
  INSERT INTO legura_menu_routes (menu_id, target, position)
    VALUES ('00000000-0000-4000-8000-000000000002', 'home', 10);
  UPDATE legura_menu_locations SET menu_id = '00000000-0000-4000-8000-000000000002'
    WHERE location = 'header';
END;
