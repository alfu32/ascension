-- Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
-- bld.stellarator@galactic: Stellarator (mesh.stellarator)
-- One composed model; loaded after seed.sql by `rom build-rules` and the game.
-- Edit here or in Meshcraft: docs/models-in-meshcraft.md.
INSERT INTO def(kind,key,name) VALUES ('mesh','mesh.stellarator','Stellarator');
INSERT INTO mesh(id,generator,params,baked) SELECT id,'composed','{}',1 FROM def WHERE key='mesh.stellarator';
WITH v(name,shape,mat,team,attach,params) AS (VALUES
  ('base','plinth','mat.precast',0,'','{"w":7.8,"d":6.6,"h":0.14,"steps":2,"inset":0.12}'),
  ('knot','custom','mat.graphite',0,'','{"file":"bld.stellarator@galactic/knot.mesh"}'),
  ('cradles','box','mat.composite_panel',0,'','{"x":-2.95,"y":0.14,"w":1.1,"d":1.5,"h":0.55,"taper":0.3,"repeat":2,"dx":5.9}'),
  ('cradle_bands','box','mat.cloth',1,'','{"x":-2.95,"y":0.5,"w":0.95,"d":1.32,"h":0.1,"repeat":2,"dx":5.9,"far":0}'),
  ('threshold','box','mat.paving',0,'','{"y":0.14,"w":4.4,"d":2.4,"h":0.03}'),
  ('ramps','box','mat.paving',0,'','{"z":-3.3,"w":4.4,"d":0.9,"h":0.1,"taper":0.2,"repeat":2,"dz":6.6}'),
  ('edge_lights','box','mat.light_strip',0,'','{"y":0.14,"z":-1.2,"w":4.2,"d":0.05,"h":0.02,"repeat":2,"dz":2.4,"far":0}'),
  ('beacons','cylinder','mat.light_strip',0,'','{"x":-3.75,"y":0.14,"z":-1.15,"w":0.12,"h":0.5,"segments":6,"repeat":2,"dx":7.5,"far":0}'))
INSERT INTO mesh_part(mesh_id,name,shape,material_id,team,attach,params)
 SELECT (SELECT id FROM def WHERE key='mesh.stellarator'), v.name, v.shape, (SELECT id FROM def WHERE key=v.mat), v.team, v.attach, v.params FROM v;
INSERT INTO entity_visual(entity_type_id,faction_id,age_id,mesh_id,material_id,scale_pct) VALUES
 ((SELECT id FROM def WHERE key='bld.stellarator'), NULL, (SELECT id FROM def WHERE key='age.galactic'), (SELECT id FROM def WHERE key='mesh.stellarator'), (SELECT id FROM def WHERE key='mat.white_metal'), 100);
