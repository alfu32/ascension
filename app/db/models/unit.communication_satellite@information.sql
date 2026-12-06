-- Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
-- unit.communication_satellite@information: Communication Satellites (mesh.communication_satellite_information)
-- One composed model; loaded after seed.sql by `rom build-rules` and the game.
-- Edit here or in Meshcraft: docs/models-in-meshcraft.md.
INSERT INTO def(kind,key,name) VALUES ('mesh','mesh.communication_satellite_information','Communication Satellites');
INSERT INTO mesh(id,generator,params,baked) SELECT id,'composed','{}',1 FROM def WHERE key='mesh.communication_satellite_information';
WITH v(name,shape,mat,team,attach,params) AS (VALUES
  ('bus','box','mat.white_metal',0,'','{"y":0.22,"w":0.4,"d":0.4,"h":0.5,"tint":"#e4e8ec"}'),
  ('band','box','mat.steel',1,'bus','{"y":0.56,"w":0.42,"d":0.42,"h":0.08}'),
  ('foil','box','mat.steel',0,'','{"y":0.22,"z":0.205,"w":0.3,"d":0.01,"h":0.3,"tint":"#c9a64a","far":0}'),
  ('mast','cylinder','mat.iron',0,'bus','{"y":0.48,"w":0.05,"h":2.2,"segments":6,"roll":90,"tint":"#7c8592"}'),
  ('wing','box','mat.steel',0,'bus','{"x":-0.85,"y":0.48,"w":1.1,"d":0.46,"h":0.03,"repeat":2,"dx":1.7,"tint":"#24365a"}'),
  ('wing_cells','box','mat.white_metal',0,'','{"x":-1.35,"y":0.51,"w":0.012,"d":0.46,"h":0.01,"repeat":5,"dx":0.25,"far":0}'),
  ('wing_cells_e','box','mat.white_metal',0,'','{"x":0.35,"y":0.51,"w":0.012,"d":0.46,"h":0.01,"repeat":5,"dx":0.25,"far":0}'),
  ('reflector','dome','mat.white_metal',0,'','{"z":0.36,"y":0.12,"w":0.62,"h":0.1,"segments":12,"pitch":120}'),
  ('reflector_aft','dome','mat.white_metal',0,'','{"z":-0.36,"y":0.12,"w":0.62,"h":0.1,"segments":12,"pitch":-120}'),
  ('feeds','cone','mat.iron',0,'','{"y":-0.06,"w":0.12,"h":0.1,"segments":6,"pitch":180,"tint":"#4a5260"}'),
  ('feed_arms','box','mat.steel',0,'','{"y":-0.02,"z":-0.15,"w":0.03,"d":0.03,"h":0.06,"repeat":2,"dz":0.3,"far":0}'),
  ('omni','cylinder','mat.white_metal',0,'','{"y":0.64,"w":0.06,"h":0.18,"segments":5,"far":0}'),
  ('omni_tip','cone','mat.white_metal',0,'','{"y":0.82,"w":0.12,"h":0.06,"segments":6,"far":0}'),
  ('apogee_motor','cone','mat.graphite',0,'','{"x":0.12,"y":0.62,"w":0.1,"h":0.08,"segments":6,"far":0}'),
  ('wheel','wheel','mat.steel',0,'','{"x":-0.12,"y":0.66,"w":0.1,"t":0.03,"spokes":3,"segments":6,"far":0}'),
  ('tip_lights','box','mat.light_strip',0,'','{"x":-1.42,"y":0.5,"w":0.04,"d":0.04,"h":0.04,"repeat":2,"dx":2.84,"far":0}'))
INSERT INTO mesh_part(mesh_id,name,shape,material_id,team,attach,params)
 SELECT (SELECT id FROM def WHERE key='mesh.communication_satellite_information'), v.name, v.shape, (SELECT id FROM def WHERE key=v.mat), v.team, v.attach, v.params FROM v;
INSERT INTO entity_visual(entity_type_id,faction_id,age_id,mesh_id,material_id,scale_pct) VALUES
 ((SELECT id FROM def WHERE key='unit.communication_satellite'), NULL, (SELECT id FROM def WHERE key='age.information'), (SELECT id FROM def WHERE key='mesh.communication_satellite_information'), (SELECT id FROM def WHERE key='mat.white_metal'), 100);
