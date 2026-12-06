-- Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
-- unit.observation_satellite@information: Observation Satellites (mesh.observation_satellite_information)
-- One composed model; loaded after seed.sql by `rom build-rules` and the game.
-- Edit here or in Meshcraft: docs/models-in-meshcraft.md.
INSERT INTO def(kind,key,name) VALUES ('mesh','mesh.observation_satellite_information','Observation Satellites');
INSERT INTO mesh(id,generator,params,baked) SELECT id,'composed','{}',1 FROM def WHERE key='mesh.observation_satellite_information';
WITH v(name,shape,mat,team,attach,params) AS (VALUES
  ('bus','box','mat.steel',0,'','{"y":0.3,"w":0.34,"d":0.34,"h":0.5,"tint":"#c9a64a"}'),
  ('band','box','mat.steel',1,'bus','{"y":0.62,"w":0.36,"d":0.36,"h":0.08}'),
  ('telescope','cylinder','mat.white_metal',0,'','{"y":0.02,"w":0.26,"h":0.3,"segments":10,"tint":"#d8dde3"}'),
  ('lens','cylinder','mat.glass',0,'','{"y":0.0,"w":0.2,"h":0.02,"segments":10}'),
  ('baffle','cylinder','mat.iron',0,'','{"y":-0.04,"w":0.28,"h":0.06,"segments":10,"tint":"#2a2e36","far":0}'),
  ('boom','cylinder','mat.iron',0,'bus','{"x":-0.17,"y":0.55,"w":0.04,"h":0.4,"segments":5,"roll":90,"tint":"#7c8592","far":0}'),
  ('wing','box','mat.steel',0,'bus','{"x":-0.98,"y":0.55,"w":1.2,"d":0.4,"h":0.03,"tint":"#24365a"}'),
  ('wing_cells','box','mat.white_metal',0,'','{"x":-1.5,"y":0.585,"w":0.012,"d":0.4,"h":0.01,"repeat":5,"dx":0.24,"far":0}'),
  ('wing_frame','box','mat.white_metal',0,'','{"x":-0.98,"y":0.57,"z":-0.2,"w":1.22,"d":0.02,"h":0.04,"repeat":2,"dz":0.4,"far":0}'),
  ('dish_arm','box','mat.steel',0,'','{"x":0.22,"y":0.5,"w":0.16,"d":0.04,"h":0.04,"tint":"#7c8592","far":0}'),
  ('dish','cone','mat.white_metal',0,'','{"x":0.36,"y":0.42,"w":0.24,"h":0.08,"segments":8,"pitch":180}'),
  ('star_tracker','cylinder','mat.iron',0,'','{"x":0.08,"y":0.82,"z":0.08,"w":0.06,"h":0.08,"segments":6,"tint":"#4a5260","far":0}'),
  ('beacon','box','mat.signal_red',0,'','{"x":-0.08,"y":0.82,"z":-0.08,"w":0.04,"d":0.04,"h":0.04,"far":0}'),
  ('wheel','wheel','mat.steel',0,'','{"y":0.7,"z":0.12,"w":0.12,"t":0.03,"spokes":3,"segments":6,"far":0}'))
INSERT INTO mesh_part(mesh_id,name,shape,material_id,team,attach,params)
 SELECT (SELECT id FROM def WHERE key='mesh.observation_satellite_information'), v.name, v.shape, (SELECT id FROM def WHERE key=v.mat), v.team, v.attach, v.params FROM v;
INSERT INTO entity_visual(entity_type_id,faction_id,age_id,mesh_id,material_id,scale_pct) VALUES
 ((SELECT id FROM def WHERE key='unit.observation_satellite'), NULL, (SELECT id FROM def WHERE key='age.information'), (SELECT id FROM def WHERE key='mesh.observation_satellite_information'), (SELECT id FROM def WHERE key='mat.steel'), 100);
