-- Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
-- unit.militia_fusion@fusion: Civil defence (mesh.militia_fusion_fusion)
-- One composed model; loaded after seed.sql by `rom build-rules` and the game.
-- Edit here or in Meshcraft: docs/models-in-meshcraft.md.
INSERT INTO def(kind,key,name) VALUES ('mesh','mesh.militia_fusion_fusion','Civil defence');
INSERT INTO mesh(id,generator,params,baked) SELECT id,'composed','{}',1 FROM def WHERE key='mesh.militia_fusion_fusion';
WITH v(name,shape,mat,team,attach,params) AS (VALUES
  ('body','figure','mat.cloth',1,'','{"attack":5,"hold_right":10,"legs":"#4d545c"}'),
  ('helmet','dome','mat.white_composite',0,'head','{"y":-0.11,"w":0.28,"h":0.15,"segments":6}'),
  ('visor','box','mat.light_strip',0,'head','{"y":-0.06,"z":0.12,"w":0.18,"d":0.02,"h":0.04,"far":0}'),
  ('vest','box','mat.signal_red',0,'body','{"y":0.5,"w":0.33,"d":0.24,"h":0.24,"far":0}'),
  ('receiver','box','mat.graphite',0,'right_hand','{"y":-0.22,"w":0.05,"d":0.075,"h":0.42}'),
  ('magazine','box','mat.graphite',0,'receiver','{"y":0.28,"z":0.06,"w":0.035,"d":0.05,"h":0.12,"pitch":155,"far":0}'),
  ('barrel','cylinder','mat.graphite',0,'receiver','{"y":0.42,"w":0.03,"h":0.2,"segments":4}'),
  ('spark','cone','mat.flash',0,'barrel','{"y":0.22,"w":0.08,"h":0.08,"segments":3,"flash":3,"far":0}'),
  ('flash','cone','mat.flash',0,'spark','{"y":0.22,"w":0.2,"h":0.22,"segments":6,"pitch":180,"far":0}'))
INSERT INTO mesh_part(mesh_id,name,shape,material_id,team,attach,params)
 SELECT (SELECT id FROM def WHERE key='mesh.militia_fusion_fusion'), v.name, v.shape, (SELECT id FROM def WHERE key=v.mat), v.team, v.attach, v.params FROM v;
INSERT INTO entity_visual(entity_type_id,faction_id,age_id,mesh_id,material_id,scale_pct) VALUES
 ((SELECT id FROM def WHERE key='unit.militia_fusion'), NULL, (SELECT id FROM def WHERE key='age.fusion'), (SELECT id FROM def WHERE key='mesh.militia_fusion_fusion'), (SELECT id FROM def WHERE key='mat.cloth'), 100);
