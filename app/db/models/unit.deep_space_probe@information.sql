-- Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
-- unit.deep_space_probe@information: Deep Space Probes (mesh.deep_space_probe_information)
-- One composed model; loaded after seed.sql by `rom build-rules` and the game.
-- Edit here or in Meshcraft: docs/models-in-meshcraft.md.
INSERT INTO def(kind,key,name) VALUES ('mesh','mesh.deep_space_probe_information','Deep Space Probes');
INSERT INTO mesh(id,generator,params,baked) SELECT id,'composed','{}',1 FROM def WHERE key='mesh.deep_space_probe_information';
WITH v(name,shape,mat,team,attach,params) AS (VALUES
  ('bus','cylinder','mat.gold',0,'','{"y":0.2,"w":0.42,"h":0.26,"segments":10}'),
  ('band','cylinder','mat.steel',1,'','{"y":0.2,"w":0.44,"h":0.26,"segments":10}'),
  ('dish','cone','mat.white_metal',0,'','{"y":0.46,"w":1.1,"h":0.2,"segments":16,"pitch":180}'),
  ('dish_face','cylinder','mat.white_metal',0,'','{"y":0.64,"w":1.12,"h":0.02,"segments":16,"tint":"#e8ecf0"}'),
  ('dish_rim','cylinder','mat.white_metal',1,'','{"y":0.6,"w":1.14,"h":0.06,"segments":16}'),
  ('feed_struts','box','mat.iron',0,'','{"x":-0.2,"y":0.66,"w":0.015,"d":0.015,"h":0.32,"repeat":2,"dx":0.4,"tint":"#4a5260","far":0}'),
  ('feed','cylinder','mat.iron',0,'','{"y":0.96,"w":0.08,"h":0.08,"segments":6,"tint":"#4a5260","far":0}'),
  ('rtg_boom','box','mat.steel',0,'','{"x":-0.62,"y":0.16,"w":0.9,"d":0.03,"h":0.03,"tint":"#7c8592"}'),
  ('rtgs','cylinder','mat.iron',1,'','{"x":-0.82,"y":0.05,"w":0.12,"h":0.22,"segments":8,"repeat":2,"dx":0.24,"tint":"#4a5260"}'),
  ('rtg_fins','box','mat.iron',0,'','{"x":-0.82,"y":0.07,"w":0.22,"d":0.012,"h":0.18,"repeat":2,"dx":0.24,"tint":"#3a404a","far":0}'),
  ('mag_boom','box','mat.white_metal',0,'','{"x":0.95,"y":0.24,"w":1.5,"d":0.016,"h":0.016}'),
  ('mag_sensor','dome','mat.white_metal',0,'','{"x":1.7,"y":0.22,"w":0.07,"h":0.05,"segments":8,"far":0}'),
  ('scan_boom','box','mat.steel',0,'','{"y":0.08,"z":0.4,"w":0.04,"d":0.55,"h":0.04,"tint":"#7c8592","far":0}'),
  ('scan_platform','box','mat.steel',1,'','{"y":0.02,"z":0.7,"w":0.18,"d":0.14,"h":0.12,"tint":"#c3cbd6"}'),
  ('camera','cylinder','mat.iron',0,'','{"y":0.08,"z":0.78,"w":0.07,"h":0.14,"segments":8,"pitch":90,"tint":"#2a2e36","far":0}'),
  ('camera_lens','cylinder','mat.glass',0,'','{"y":0.08,"z":0.92,"w":0.05,"h":0.01,"segments":8,"pitch":90,"far":0}'),
  ('thrusters','cone','mat.iron',0,'','{"x":-0.12,"y":0.04,"z":-0.12,"w":0.05,"h":0.06,"segments":6,"pitch":180,"repeat":2,"dx":0.24,"tint":"#4a5260","far":0}'),
  ('engine_glow','cylinder','mat.light_strip',0,'','{"y":0.04,"w":0.1,"h":0.02,"segments":8,"far":0}'),
  ('wheel','wheel','mat.steel',0,'','{"y":0.34,"z":0.2,"yaw":90,"w":0.12,"t":0.03,"spokes":3,"segments":6,"far":0}'),
  ('light','box','mat.signal_red',0,'','{"x":-0.94,"y":0.3,"w":0.04,"d":0.04,"h":0.04,"far":0}'))
INSERT INTO mesh_part(mesh_id,name,shape,material_id,team,attach,params)
 SELECT (SELECT id FROM def WHERE key='mesh.deep_space_probe_information'), v.name, v.shape, (SELECT id FROM def WHERE key=v.mat), v.team, v.attach, v.params FROM v;
INSERT INTO entity_visual(entity_type_id,faction_id,age_id,mesh_id,material_id,scale_pct) VALUES
 ((SELECT id FROM def WHERE key='unit.deep_space_probe'), NULL, (SELECT id FROM def WHERE key='age.information'), (SELECT id FROM def WHERE key='mesh.deep_space_probe_information'), (SELECT id FROM def WHERE key='mat.gold'), 100);
