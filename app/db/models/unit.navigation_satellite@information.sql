-- Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
-- unit.navigation_satellite@information: Navigation Satellites (mesh.navigation_satellite_information)
-- One composed model; loaded after seed.sql by `rom build-rules` and the game.
-- Edit here or in Meshcraft: docs/models-in-meshcraft.md.
INSERT INTO def(kind,key,name) VALUES ('mesh','mesh.navigation_satellite_information','Navigation Satellites');
INSERT INTO mesh(id,generator,params,baked) SELECT id,'composed','{}',1 FROM def WHERE key='mesh.navigation_satellite_information';
WITH v(name,shape,mat,team,attach,params) AS (VALUES
  ('bus','box','mat.steel',0,'','{"y":0.22,"w":0.36,"d":0.42,"h":0.44,"tint":"#7c8ea6"}'),
  ('band','box','mat.steel',1,'bus','{"y":0.5,"w":0.38,"d":0.44,"h":0.08}'),
  ('nadir_plate','box','mat.white_metal',0,'','{"y":0.16,"w":0.42,"d":0.42,"h":0.06}'),
  ('helices','cylinder','mat.white_metal',0,'','{"x":-0.13,"y":0.0,"z":-0.13,"w":0.06,"h":0.16,"segments":6,"repeat":3,"dx":0.13}'),
  ('helices_s','cylinder','mat.white_metal',0,'','{"x":-0.13,"y":0.0,"z":0.13,"w":0.06,"h":0.16,"segments":6,"repeat":3,"dx":0.13,"far":0}'),
  ('helix_mid','cylinder','mat.white_metal',0,'','{"y":-0.02,"w":0.08,"h":0.18,"segments":6,"far":0}'),
  ('mast','cylinder','mat.iron',0,'bus','{"y":0.4,"w":0.05,"h":1.6,"segments":6,"roll":90,"tint":"#7c8592"}'),
  ('wing','box','mat.steel',0,'bus','{"x":-0.6,"y":0.4,"w":0.7,"d":0.5,"h":0.03,"repeat":2,"dx":1.2,"tint":"#24365a"}'),
  ('wing_cells','box','mat.white_metal',0,'','{"x":-0.9,"y":0.43,"w":0.012,"d":0.5,"h":0.01,"repeat":3,"dx":0.3,"far":0}'),
  ('wing_cells_e','box','mat.white_metal',0,'','{"x":0.3,"y":0.43,"w":0.012,"d":0.5,"h":0.01,"repeat":3,"dx":0.3,"far":0}'),
  ('radiator','box','mat.white_metal',0,'','{"y":0.58,"w":0.3,"d":0.36,"h":0.04,"tint":"#d8dde3"}'),
  ('clocks','cylinder','mat.gold',0,'','{"x":-0.07,"y":0.62,"w":0.08,"h":0.1,"segments":6,"repeat":2,"dx":0.14,"far":0}'),
  ('laser_reflector','box','mat.glass',0,'','{"x":0.12,"y":0.16,"z":0.22,"w":0.1,"d":0.02,"h":0.08,"far":0}'),
  ('wheel','wheel','mat.steel',0,'','{"y":0.66,"z":0.12,"w":0.1,"t":0.03,"spokes":3,"segments":6,"far":0}'),
  ('beacon','box','mat.signal_red',0,'','{"x":0.1,"y":0.66,"z":-0.12,"w":0.04,"d":0.04,"h":0.04,"far":0}'))
INSERT INTO mesh_part(mesh_id,name,shape,material_id,team,attach,params)
 SELECT (SELECT id FROM def WHERE key='mesh.navigation_satellite_information'), v.name, v.shape, (SELECT id FROM def WHERE key=v.mat), v.team, v.attach, v.params FROM v;
INSERT INTO entity_visual(entity_type_id,faction_id,age_id,mesh_id,material_id,scale_pct) VALUES
 ((SELECT id FROM def WHERE key='unit.navigation_satellite'), NULL, (SELECT id FROM def WHERE key='age.information'), (SELECT id FROM def WHERE key='mesh.navigation_satellite_information'), (SELECT id FROM def WHERE key='mat.steel'), 100);
