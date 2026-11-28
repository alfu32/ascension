-- Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
-- unit.militia_classical@classical: Levy (mesh.militia_classical_classical)
-- One composed model; loaded after seed.sql by `rom build-rules` and the game.
-- Edit here or in Meshcraft: docs/models-in-meshcraft.md.
INSERT INTO def(kind,key,name) VALUES ('mesh','mesh.militia_classical_classical','Levy');
INSERT INTO mesh(id,generator,params,baked) SELECT id,'composed','{}',1 FROM def WHERE key='mesh.militia_classical_classical';
WITH v(name,shape,mat,team,attach,params) AS (VALUES
  ('body','figure','mat.cloth',1,'','{"attack":1,"hold_right":12,"hold_left":25}'),
  ('cap','dome','mat.felt',0,'head','{"y":-0.11,"w":0.235,"h":0.13,"segments":8}'),
  ('buckler','shield','mat.leather',0,'left_hand','{"y":0.06,"z":0.07,"yaw":-15,"w":0.3,"t":0.03,"boss":0.06,"segments":8,"rim":"#5a3d26"}'),
  ('spear','cylinder','mat.timber',0,'right_hand','{"y":-0.45,"w":0.035,"h":1.6,"segments":4}'),
  ('spear_tip','cone','mat.iron',0,'spear','{"y":1.6,"w":0.07,"h":0.16,"segments":4}'))
INSERT INTO mesh_part(mesh_id,name,shape,material_id,team,attach,params)
 SELECT (SELECT id FROM def WHERE key='mesh.militia_classical_classical'), v.name, v.shape, (SELECT id FROM def WHERE key=v.mat), v.team, v.attach, v.params FROM v;
INSERT INTO entity_visual(entity_type_id,faction_id,age_id,mesh_id,material_id,scale_pct) VALUES
 ((SELECT id FROM def WHERE key='unit.militia_classical'), NULL, (SELECT id FROM def WHERE key='age.classical'), (SELECT id FROM def WHERE key='mesh.militia_classical_classical'), (SELECT id FROM def WHERE key='mat.cloth'), 100);
