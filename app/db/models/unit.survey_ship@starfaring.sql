-- Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
-- unit.survey_ship@starfaring: Survey Ship (mesh.survey_ship_starfaring)
-- One composed model; loaded after seed.sql by `rom build-rules` and the game.
-- Edit here or in Meshcraft: docs/models-in-meshcraft.md.
INSERT INTO def(kind,key,name) VALUES ('mesh','mesh.survey_ship_starfaring','Survey Ship');
INSERT INTO mesh(id,generator,params,baked) SELECT id,'composed','{}',1 FROM def WHERE key='mesh.survey_ship_starfaring';
WITH v(name,shape,mat,team,attach,params) AS (VALUES
  ('body','cylinder','mat.iron',0,'','{"y":0.34,"z":-0.8,"w":0.36,"h":1.35,"segments":8,"pitch":90,"tint":"#b4bcc8"}'),
  ('nose','cone','mat.steel',0,'','{"y":0.34,"z":0.55,"w":0.36,"h":0.32,"segments":8,"pitch":90,"tint":"#c3cbd6"}'),
  ('band','cylinder','mat.steel',1,'','{"y":0.34,"z":-0.25,"w":0.4,"h":0.3,"segments":8,"pitch":90}'),
  ('boom','cylinder','mat.iron',0,'','{"y":0.34,"z":0.8,"w":0.05,"h":0.5,"segments":4,"pitch":90,"tint":"#7c8592"}'),
  ('probe','cone','mat.steel',1,'','{"y":0.34,"z":1.3,"w":0.12,"h":0.16,"segments":5,"pitch":90}'),
  ('dish_post','cylinder','mat.iron',0,'','{"y":0.5,"z":0.25,"w":0.06,"h":0.22,"segments":4,"tint":"#7c8592"}'),
  ('dish','dome','mat.white_metal',0,'','{"y":0.72,"z":0.25,"w":0.85,"h":0.1,"segments":12,"pitch":30}'),
  ('panels','box','mat.solar_panel',0,'','{"x":-0.66,"y":0.32,"z":-0.5,"w":0.82,"d":0.4,"h":0.03,"repeat":2,"dx":1.32}'),
  ('struts','box','mat.steel',1,'','{"x":-0.66,"y":0.31,"z":-0.5,"w":0.9,"d":0.08,"h":0.05,"repeat":2,"dx":1.32}'),
  ('fin','box','mat.steel',1,'','{"y":0.48,"z":-0.75,"w":0.04,"d":0.38,"h":0.24,"taper":0.5}'),
  ('engines','cylinder','mat.iron',0,'','{"x":-0.22,"y":0.3,"z":-1.05,"w":0.18,"h":0.36,"segments":6,"pitch":90,"repeat":2,"dx":0.44,"tint":"#4a5260"}'),
  ('drives','wheel','mat.glow',0,'','{"x":-0.22,"y":0.3,"z":-1.07,"yaw":90,"w":0.15,"t":0.04,"spokes":0,"segments":6,"repeat":2,"dx":0.44}'),
  ('dish_back','dome','mat.white_metal',0,'','{"y":0.72,"z":0.25,"w":0.85,"h":0.2,"segments":12,"pitch":-150,"far":0}'),
  ('feed','cylinder','mat.iron',0,'','{"y":0.72,"z":0.25,"w":0.04,"h":0.3,"segments":4,"pitch":30,"far":0}'),
  ('subreflector','dome','mat.white_metal',0,'','{"y":0.98,"z":0.4,"w":0.09,"h":0.04,"segments":8,"pitch":210,"far":0}'),
  ('dish_rim','cylinder','mat.steel',0,'','{"y":0.715,"z":0.25,"w":0.88,"h":0.03,"segments":16,"pitch":30,"tint":"#9aa4b2","far":0}'),
  ('dish_yoke','box','mat.steel',0,'','{"y":0.66,"z":0.25,"w":0.2,"d":0.08,"h":0.08,"tint":"#8e97a3","far":0}'),
  ('frames','cylinder','mat.steel',0,'','{"y":0.34,"z":-0.72,"w":0.39,"h":0.04,"segments":12,"pitch":90,"repeat":4,"dz":0.3,"tint":"#8e97a3","far":0}'),
  ('deck','box','mat.steel',0,'','{"y":0.48,"w":0.24,"d":0.6,"h":0.12,"taper":0.2,"tint":"#c3cbd6","far":0}'),
  ('deck_windows','box','mat.light_strip',0,'','{"y":0.545,"z":0.3,"w":0.16,"d":0.02,"h":0.04,"far":0}'),
  ('deck_side_windows','box','mat.light_strip',0,'','{"x":-0.115,"y":0.53,"w":0.02,"d":0.4,"h":0.03,"repeat":2,"dx":0.23,"far":0}'),
  ('deck_stripe','box','mat.steel',1,'','{"y":0.6,"z":-0.05,"w":0.1,"d":0.45,"h":0.015,"far":0}'),
  ('bay','box','mat.steel',0,'','{"y":0.12,"z":0.3,"w":0.22,"d":0.5,"h":0.12,"taper":0.2,"tint":"#8e97a3","far":0}'),
  ('bay_lenses','box','mat.light_strip',0,'','{"x":-0.06,"y":0.12,"z":0.555,"w":0.06,"d":0.02,"h":0.06,"repeat":2,"dx":0.12,"far":0}'),
  ('plates','box','mat.composite_panel',0,'','{"x":-0.19,"y":0.3,"z":-0.95,"w":0.03,"d":0.26,"h":0.1,"repeat":2,"dx":0.38,"tint":"#8994a3","far":0}'),
  ('plates_2','box','mat.composite_panel',0,'','{"x":-0.19,"y":0.3,"z":-0.62,"w":0.03,"d":0.22,"h":0.1,"repeat":2,"dx":0.38,"tint":"#8994a3","far":0}'),
  ('side_booms','cylinder','mat.iron',0,'','{"x":-0.18,"y":0.34,"z":0.25,"w":0.03,"h":0.42,"segments":4,"roll":-90,"far":0}'),
  ('side_booms_e','cylinder','mat.iron',0,'','{"x":0.18,"y":0.34,"z":0.25,"w":0.03,"h":0.42,"segments":4,"roll":90,"far":0}'),
  ('boom_heads','dome','mat.white_metal',0,'','{"x":-0.62,"y":0.3,"z":0.25,"w":0.1,"h":0.1,"segments":8,"repeat":2,"dx":1.24,"far":0}'),
  ('boom_head_bases','cylinder','mat.steel',1,'','{"x":-0.62,"y":0.27,"z":0.25,"w":0.1,"h":0.04,"segments":8,"repeat":2,"dx":1.24,"far":0}'),
  ('whip','cylinder','mat.iron',0,'','{"x":0.08,"y":0.54,"z":-0.2,"w":0.015,"h":0.42,"segments":3,"far":0}'),
  ('whip_2','cylinder','mat.iron',0,'','{"x":-0.08,"y":0.54,"z":-0.25,"w":0.015,"h":0.3,"segments":3,"far":0}'),
  ('boom_rings','cylinder','mat.steel',0,'','{"y":0.34,"z":0.95,"w":0.08,"h":0.03,"segments":6,"repeat":3,"dz":0.12,"pitch":90,"tint":"#9aa4b2","far":0}'),
  ('panel_frames','box','mat.white_metal',0,'','{"x":-0.66,"y":0.315,"z":-0.29,"w":0.84,"d":0.025,"h":0.04,"repeat":2,"dx":1.32,"far":0}'),
  ('panel_frames_aft','box','mat.white_metal',0,'','{"x":-0.66,"y":0.315,"z":-0.71,"w":0.84,"d":0.025,"h":0.04,"repeat":2,"dx":1.32,"far":0}'),
  ('panel_cells','box','mat.white_metal',0,'','{"x":-0.88,"y":0.345,"z":-0.5,"w":0.012,"d":0.4,"h":0.012,"repeat":4,"dx":0.15,"far":0}'),
  ('panel_cells_e','box','mat.white_metal',0,'','{"x":0.44,"y":0.345,"z":-0.5,"w":0.012,"d":0.4,"h":0.012,"repeat":4,"dx":0.15,"far":0}'),
  ('hinges','box','mat.steel',0,'','{"x":-0.23,"y":0.29,"z":-0.5,"w":0.08,"d":0.12,"h":0.08,"repeat":2,"dx":0.46,"tint":"#8e97a3","far":0}'),
  ('tip_light_port','box','mat.signal_red',0,'','{"x":-1.09,"y":0.32,"z":-0.5,"w":0.04,"d":0.05,"h":0.05,"far":0}'),
  ('tip_light_stbd','box','mat.light_strip',0,'','{"x":1.09,"y":0.32,"z":-0.5,"w":0.04,"d":0.05,"h":0.05,"far":0}'),
  ('beacon','box','mat.signal_red',0,'','{"y":0.72,"z":-0.75,"w":0.04,"d":0.04,"h":0.04,"far":0}'),
  ('radiator','box','mat.white_metal',0,'','{"y":0.53,"z":-0.5,"w":0.5,"d":0.2,"h":0.02,"far":0}'),
  ('radiator_ribs','box','mat.iron',0,'','{"x":-0.2,"y":0.55,"z":-0.5,"w":0.02,"d":0.2,"h":0.015,"repeat":5,"dx":0.1,"tint":"#4a5260","far":0}'),
  ('rcs','box','mat.steel',0,'','{"x":-0.2,"y":0.42,"z":0.42,"w":0.05,"d":0.08,"h":0.06,"repeat":2,"dx":0.4,"tint":"#8e97a3","far":0}'),
  ('rcs_aft','box','mat.steel',0,'','{"x":-0.2,"y":0.42,"z":-1,"w":0.05,"d":0.08,"h":0.06,"repeat":2,"dx":0.4,"tint":"#8e97a3","far":0}'),
  ('engines_bell','cylinder','mat.cast_iron',0,'','{"x":-0.22,"y":0.3,"z":-1.11,"w":0.209,"h":0.12,"segments":8,"pitch":90,"taper":0.2,"repeat":2,"dx":0.44,"far":0}'),
  ('engines_band','cylinder','mat.steel',0,'','{"x":-0.22,"y":0.3,"z":-0.834,"w":0.191,"h":0.05,"segments":8,"pitch":90,"repeat":2,"dx":0.44,"tint":"#9aa4b2","far":0}'),
  ('engines_throat','cylinder','mat.glow',0,'','{"x":-0.22,"y":0.3,"z":-1.125,"w":0.162,"h":0.012,"segments":8,"pitch":90,"repeat":2,"dx":0.44,"far":0}'),
  ('engines_plume','cone','mat.glow',0,'','{"x":-0.22,"y":0.3,"z":-1.12,"w":0.126,"h":0.081,"segments":8,"pitch":-90,"repeat":2,"dx":0.44,"far":0}'),
  ('emitter','cylinder','mat.iron',0,'','{"y":0.2,"z":0.45,"w":0.08,"h":0.3,"segments":4,"pitch":90,"tint":"#4a5260","far":0}'),
  ('spark','cone','mat.flash',0,'','{"y":0.2,"z":0.77,"w":0.14,"h":0.14,"segments":3,"pitch":90,"flash":1,"far":0}'),
  ('bolt','cylinder','mat.light_strip',0,'spark','{"y":0.2,"w":0.05,"h":0.6,"segments":3,"far":0}'))
INSERT INTO mesh_part(mesh_id,name,shape,material_id,team,attach,params)
 SELECT (SELECT id FROM def WHERE key='mesh.survey_ship_starfaring'), v.name, v.shape, (SELECT id FROM def WHERE key=v.mat), v.team, v.attach, v.params FROM v;
INSERT INTO entity_visual(entity_type_id,faction_id,age_id,mesh_id,material_id,scale_pct) VALUES
 ((SELECT id FROM def WHERE key='unit.survey_ship'), NULL, (SELECT id FROM def WHERE key='age.starfaring'), (SELECT id FROM def WHERE key='mesh.survey_ship_starfaring'), (SELECT id FROM def WHERE key='mat.steel'), 100);
