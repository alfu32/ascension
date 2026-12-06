-- Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
-- bld.space_centre@automation: Space Centre (mesh.space_centre_automation)
-- One composed model; loaded after seed.sql by `rom build-rules` and the game.
-- Edit here or in Meshcraft: docs/models-in-meshcraft.md.
INSERT INTO def(kind,key,name) VALUES ('mesh','mesh.space_centre_automation','Space Centre');
INSERT INTO mesh(id,generator,params,baked) SELECT id,'composed','{}',1 FROM def WHERE key='mesh.space_centre_automation';
WITH v(name,shape,mat,team,attach,params) AS (VALUES
  ('apron','plinth','mat.concrete',0,'','{"w":5.7,"d":5.7,"h":0.04,"steps":1}'),
  ('edge_glow','box','mat.light_strip',0,'','{"y":0.04,"z":2.8,"w":5.5,"d":0.05,"h":0.02,"far":0}'),
  ('crawlerway','box','mat.paving',0,'','{"x":0.1,"y":0.04,"z":-1.2,"w":2.4,"d":0.7,"h":0.015,"far":0}'),
  ('pad','cylinder','mat.concrete',0,'','{"x":-1.35,"y":0.04,"z":-1.3,"w":2.2,"h":0.3,"segments":10}'),
  ('trench','box','mat.graphite',0,'','{"x":-1.35,"y":0.04,"z":-0.05,"w":0.6,"d":0.5,"h":0.03,"far":0}'),
  ('flame_deflector','box','mat.graphite',0,'','{"x":-1.35,"y":0.34,"z":-1.3,"w":0.9,"d":0.9,"h":0.04,"far":0}'),
  ('rocket','cylinder','mat.white_composite',0,'','{"x":-1.35,"y":0.38,"z":-1.3,"w":0.529,"h":2.9,"segments":10}'),
  ('rocket_band','cylinder','mat.white_composite',1,'','{"x":-1.35,"y":1.55,"z":-1.3,"w":0.5519999999999999,"h":0.4,"segments":10}'),
  ('interstage','cylinder','mat.graphite',0,'','{"x":-1.35,"y":2.2,"z":-1.3,"w":0.5519999999999999,"h":0.1,"segments":10,"far":0}'),
  ('fairing','cylinder','mat.white_composite',0,'','{"x":-1.35,"y":3.28,"z":-1.3,"w":0.598,"h":0.4,"segments":10}'),
  ('rocket_nose','cone','mat.white_composite',0,'','{"x":-1.35,"y":3.68,"z":-1.3,"w":0.598,"h":0.55,"segments":10}'),
  ('bells','cone','mat.graphite',0,'','{"x":-1.42,"y":0.36,"z":-1.3,"w":0.18,"h":0.14,"segments":6,"repeat":2,"dx":0.14,"far":0}'),
  ('gantry','box','mat.iron',1,'','{"x":-1.35,"y":0.34,"z":-2.05,"w":0.5,"d":0.5,"h":4.0}'),
  ('gantry_posts','cylinder','mat.iron',0,'','{"x":-1.62,"y":0.34,"z":-1.78,"w":0.06,"h":4.1,"segments":4,"repeat":2,"dx":0.54,"tint":"#d0d0cc","far":0}'),
  ('gantry_decks','box','mat.steel',0,'','{"x":-1.35,"y":1.2,"z":-2.05,"w":0.62,"d":0.62,"h":0.06,"far":0}'),
  ('gantry_deck_hi','box','mat.steel',0,'','{"x":-1.35,"y":2.5,"z":-2.05,"w":0.62,"d":0.62,"h":0.06,"far":0}'),
  ('gantry_top','box','mat.iron',1,'','{"x":-1.35,"y":4.34,"z":-2.05,"w":0.6,"d":0.6,"h":0.2}'),
  ('arm_low','box','mat.iron',1,'','{"x":-1.35,"y":1.9,"z":-1.62,"w":0.14,"d":0.45,"h":0.1,"far":0}'),
  ('arm_high','box','mat.iron',1,'','{"x":-1.35,"y":3.1,"z":-1.62,"w":0.14,"d":0.45,"h":0.1,"far":0}'),
  ('lightning_mast','cylinder','mat.steel',0,'','{"x":-1.35,"y":4.54,"z":-2.05,"w":0.05,"h":0.8,"segments":4,"far":0}'),
  ('mast_light','box','mat.signal_red',0,'','{"x":-1.35,"y":5.34,"z":-2.05,"w":0.09,"d":0.09,"h":0.09,"far":0}'),
  ('hall','box','mat.white_composite',0,'','{"x":1.45,"y":0.04,"z":-1.1,"w":2.3,"d":2.2,"h":2.4,"door":0.9,"door_h":2.0,"door_x":-0.3,"opening":"#2a2e36","windows":3,"window_w":0.4,"window_h":0.3,"window_y":1.4}'),
  ('hall_fascia','box','mat.white_composite',1,'','{"x":1.45,"y":2.14,"z":-1.1,"w":2.36,"d":2.26,"h":0.46}'),
  ('hall_flag','box','mat.white_composite',1,'','{"x":2.2,"y":1.6,"z":0.02,"w":0.5,"d":0.02,"h":0.6,"far":0}'),
  ('hall_roof','flat_roof','mat.concrete',0,'','{"x":1.45,"y":2.6,"z":-1.1,"w":2.3,"d":2.2,"t":0.05,"parapet":0.06,"far":0}'),
  ('blockhouse','box','mat.concrete',0,'','{"x":1.4,"y":0.04,"z":1.55,"w":2.1,"d":1.2,"h":0.6,"windows":3,"window_w":0.3,"window_h":0.14,"window_y":0.32}'),
  ('blockhouse_roof','dome','mat.concrete',0,'','{"x":1.4,"y":0.64,"z":1.55,"w":1.2,"h":0.3,"segments":10}'),
  ('blockhouse_band','box','mat.white_composite',1,'','{"x":1.4,"y":0.5,"z":1.55,"w":2.14,"d":1.24,"h":0.08,"far":0}'),
  ('aerials','cylinder','mat.steel',0,'','{"x":0.6,"y":0.94,"z":1.55,"w":0.03,"h":0.5,"segments":3,"repeat":2,"dx":1.6,"far":0}'),
  ('dish_post','cylinder','mat.white_metal',0,'','{"x":-1.75,"y":0.04,"z":1.55,"w":0.18,"h":0.9,"segments":6}'),
  ('dish_yoke','box','mat.steel',0,'','{"x":-1.75,"y":0.9,"z":1.55,"w":0.4,"d":0.12,"h":0.2,"far":0}'),
  ('dish','dome','mat.white_metal',0,'','{"x":-1.75,"y":1.05,"z":1.55,"yaw":200,"w":1.5,"h":0.18,"segments":12,"pitch":50}'),
  ('dish_back','dome','mat.white_metal',0,'','{"x":-1.75,"y":1.05,"z":1.55,"yaw":200,"w":1.5,"h":0.32,"segments":12,"pitch":-130,"far":0}'),
  ('dish_feed','cylinder','mat.iron',0,'','{"x":-1.75,"y":1.05,"z":1.55,"yaw":200,"w":0.05,"h":0.55,"segments":4,"pitch":50,"far":0}'),
  ('tanks','dome','mat.white_metal',0,'','{"x":-2.35,"y":0.04,"z":0.15,"w":0.75,"h":0.75,"segments":10,"repeat":2,"dz":0.85}'),
  ('tank_band','cylinder','mat.white_metal',1,'','{"x":-2.35,"y":0.04,"z":0.15,"w":0.78,"h":0.16,"segments":10,"repeat":2,"dz":0.85,"far":0}'),
  ('pipe','box','mat.steel',0,'','{"x":-1.95,"y":0.04,"z":-0.35,"w":0.1,"d":0.9,"h":0.08,"far":0}'),
  ('fence','fence','mat.steel',0,'','{"w":5.6,"d":5.6,"h":0.3,"spacing":0.7,"rails":1,"ring":1,"gap":1.2,"far":0}'),
  ('boosters','cylinder','mat.white_composite',0,'','{"x":-1.72,"y":0.38,"z":-1.3,"w":0.2,"h":1.6,"segments":8,"repeat":2,"dx":0.74}'),
  ('booster_noses','cone','mat.white_composite',1,'','{"x":-1.72,"y":1.98,"z":-1.3,"w":0.2,"h":0.3,"segments":8,"repeat":2,"dx":0.74,"far":0}'),
  ('dish2_post','cylinder','mat.white_metal',0,'','{"x":-0.6,"y":0.04,"z":2.2,"w":0.12,"h":0.6,"segments":6,"far":0}'),
  ('dish2','dome','mat.white_metal',0,'','{"x":-0.6,"y":0.64,"z":2.2,"yaw":160,"w":0.8,"h":0.1,"segments":10,"pitch":55}'))
INSERT INTO mesh_part(mesh_id,name,shape,material_id,team,attach,params)
 SELECT (SELECT id FROM def WHERE key='mesh.space_centre_automation'), v.name, v.shape, (SELECT id FROM def WHERE key=v.mat), v.team, v.attach, v.params FROM v;
INSERT INTO entity_visual(entity_type_id,faction_id,age_id,mesh_id,material_id,scale_pct) VALUES
 ((SELECT id FROM def WHERE key='bld.space_centre'), NULL, (SELECT id FROM def WHERE key='age.automation'), (SELECT id FROM def WHERE key='mesh.space_centre_automation'), (SELECT id FROM def WHERE key='mat.concrete'), 100);
