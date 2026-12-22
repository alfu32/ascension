#!/usr/bin/env python3
# Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
"""Generate the content catalogue described in docs/content.md (stdlib only)."""
import argparse
import sys
from collections import defaultdict
from pathlib import Path

sys.dont_write_bytecode = True  # the star table is a module beside this file: leave no __pycache__
from stars import cluster_summary, curation_summary, star_sql  # noqa: E402

SEED = Path(__file__).resolve().parents[1] / 'seed.sql'
BEGIN = '-- BEGIN GENERATED CONTENT'
END = '-- END GENERATED CONTENT'
# The copyright notice, the seed's first line (task 178).
NOTICE = '-- Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.\n'
AGES = 'ancient classical medieval gunpowder enlightenment industrial modern information automation fusion starfaring expansion abundance galactic federation'.split()
# Ages whose name is not their key (task 146, owner 2026-11-23: "the information age should be
# called the freedom age"; task 155, owner 2026-11-25: "i'd rename it spacefaring age and the
# expansion age i'd make into starfaring age", and issue #160: "Please rename the gunpowder age to
# the age of discovery"; task 164, owner 2026-11-26: "rename 13 to age of galactic war", and age 14,
# the galactic federation); the keys stay.
AGE_NAMES = {'gunpowder': 'Discovery', 'information': 'Freedom', 'starfaring': 'Spacefaring',
             'expansion': 'Starfaring', 'galactic': 'Galactic War', 'federation': 'Galactic Federation'}
# Task 155: the advance into an age costs this share (percent) of the usual price and research
# time. The owner found the spacefaring age (key `starfaring`) came too soon; the fusion age
# before it now opens the own star system.
AGE_ADVANCE_PCT = {'starfaring': 150}
# Task 216 (owner, 2026-12-06: "the age advances 12–14 should cost too"): the advances into the
# last three ages, free before, pay this percent of the usual price (not of the time), so they
# continue the curve of the earlier advances at about x1.65 an age: 80 100, 130 150 and 218 050
# of food and knowledge after the library factor. The Age of Abundance halves the last two.
LATE_ADVANCE_PRICE_PCT = {'abundance': 150, 'galactic': 225, 'federation': 350}
# Task 216 (owner: "what's the motivation to advance?"): a strong lasting bonus on each of the
# last two advances. The Age of Galactic War raises all income (an INCOME_STEP_PCT step); the
# Galactic Federation speeds research by a quarter (`research_time` x0.8) and adds armour to every
# unit (its tags in ADVANCE_ARMOUR_TAGS: every unit carries one of them, the orbiters excepted).
ADVANCE_RESEARCH_TIME_PCT = {'federation': 80}
ADVANCE_ARMOUR = {'federation': 2}
ADVANCE_ARMOUR_TAGS = ('military', 'civilian')
# Ages the generator adds after the seed's own (task 164, owner 2026-11-26: "add age 14 the
# galactic federation"), each like the age it names in era, map scale, view and colonisation.
# Defined just before the track levels, so the ids of the seed and of earlier content stay.
LATER_AGES = {'federation': 'galactic'}
# Task 243 (owner, 2026-12-11: "buildings in construction have to have scaffolding around them
# starting with the classical age, starting with the industrial age there should be a crane too
# while starting with automation age buildings will be built by a 3d printing rig"): the look of
# a building site (`age.construction`) from each of these ages on; earlier ages keep `frame`
# (bare timber poles and shear legs). Drawing only.
CONSTRUCTION_FROM = {'classical': 'scaffold', 'industrial': 'crane', 'automation': 'printer'}
# Task 209 (owner, 2026-12-05: "the base prices for newly available units (after age upgrade) as
# well as price increase for research should be higher from one age to another ... spaceships
# should have a base price at least 10x higher"): percent of its authored price a unit costs by the
# age it first appears in (`first_age_id`), with its ramp, and a technology by the age it needs;
# buildings keep their prices. By age ordinal; the spacefaring age and later (spaceships and every
# unit of the space era) ten times.
PRICE_PCT = [100, 100, 120, 140, 170, 200, 240, 300, 360, 440, 1000, 1000, 1000, 1000, 1000]
# Task 214 (owner, issue #217: library research costs should climb by a "slightly bigger" per-age
# coefficient): the researches of the library (the track levels, the age advances and its projects)
# pay the unit factor to the power 1.25 instead, rounded to 5 percent: 6.35 times in the Fusion
# age, 17.8 times from the Spacefaring age. Every other research keeps PRICE_PCT.
RESEARCH_PRICE_PCT = [100, 100, 125, 150, 195, 240, 300, 395, 495, 635, 1780, 1780, 1780, 1780, 1780]
# Other researches that pay RESEARCH_PRICE_PCT (task 214, owner: the automated colonies' research
# is priced with the steeper factor).
STEEP_RESEARCH = {'tech.auto_colonies'}
# The economy follows (task 209): the advance into an age multiplies the income of every base
# resource and the commerce cap by this percent (`mul` modifiers, so they compound and keep the
# research bonuses in proportion), so an age takes at most about half as long again as before the
# prices rose. The Age of Abundance halves every price (ABUNDANCE_COST_PCT).
INCOME_STEP_PCT = {'medieval': 105, 'gunpowder': 115, 'enlightenment': 120, 'industrial': 115,
                   'modern': 120, 'information': 125, 'automation': 125, 'fusion': 130,
                   'starfaring': 220, 'expansion': 110, 'galactic': 125}
# The advance into the Age of Abundance multiplies every price by this percent (`cost.all`). It was
# 0, nothing cost anything; task 214 (owner, 2026-12-06: zero cost "takes away the incentive to
# build"): half price.
ABUNDANCE_COST_PCT = 50
BASE_RESOURCES = ('food', 'timber', 'metal', 'wealth', 'knowledge', 'oil', 'energy')


def age_name(age):
    """Display name of age `age` (an index into AGES)."""
    return AGE_NAMES.get(AGES[age], AGES[age].title())


TRACKS = {
    'military': 'Militia|Drill|Standing Army|Conscription|Professional Army|Combined Arms|Mechanised Warfare|Network Warfare|Autonomous Command|Orbital Doctrine|Fleet Doctrine|Grand Strategy|Total Defence|Collective Security',
    'civic': 'Chiefdom|City State|Kingdom|Charter|Constitution|Nation State|Federation|Information Society|Planned Society|Continental Union|Interplanetary Law|Commonwealth|Galactic Charter|Federal Compact',
    'commerce': 'Barter|Coinage|Trade Routes|Banking|Joint Stock|Industry|Mass Production|Globalisation|Automated Logistics|Fusion Economy|Trade Lanes|Post-scarcity Markets|Galactic Exchange|Common Market',
    'science': 'Writing|Mathematics|Astronomy|Optics|Natural Philosophy|Electricity|Electronics|Computing|Machine Learning|Fusion Power|Spacetime Theory|Matter Synthesis|Unified Theory|Cosmic Engineering',
}
# key, name, page, age, track level, HP, timber, footprint, per-city limit
BUILDINGS = [
    ('city', 'City', 'economic', 0, '', 1200, 300, 7, 0),
    ('farm', 'Farm', 'economic', 0, '', 400, 50, 4, 5),
    ('woodcutter_camp', "Woodcutter's Camp", 'economic', 0, '', 500, 60, 4, 0),
    ('library', 'Library', 'economic', 0, '', 800, 60, 4, 1),
    ('market', 'Market', 'economic', 0, 'commerce.1', 800, 80, 4, 1),
    ('granary', 'Granary', 'economic', 1, 'science.1', 800, 80, 4, 1),
    ('lumber_mill', 'Lumber Mill', 'economic', 1, 'science.1', 800, 80, 4, 1),
    ('mine', 'Mine', 'economic', 1, '', 600, 80, 4, 0),
    ('university', 'University', 'economic', 1, 'science.1', 800, 100, 4, 1),
    ('temple', 'Temple', 'economic', 1, 'civic.1', 800, 80, 4, 1),
    ('smelter', 'Smelter', 'economic', 2, 'science.2', 1000, 120, 4, 1),
    ('oil_well', 'Oil Well', 'economic', 5, '', 600, 120, 2, 0),
    ('refinery', 'Refinery', 'economic', 5, 'science.5', 1200, 160, 4, 1),
    ('fusion_plant', 'Fusion Plant', 'economic', 9, 'science.9', 1800, 200, 4, 1),
    ('barracks', 'Barracks', 'military', 0, 'military.1', 1000, 60, 4, 0),
    ('tower', 'Tower', 'military', 1, 'military.1', 1000, 80, 2, 0),
    ('dock', 'Dock', 'military', 0, 'commerce.1', 1000, 100, 4, 0),
    ('stable', 'Stable', 'military', 1, 'military.1', 1000, 100, 4, 0),
    ('siege_workshop', 'Siege Workshop', 'military', 1, 'military.2', 1200, 120, 4, 0),
    ('fort', 'Fort', 'military', 2, 'civic.2', 2200, 200, 6, 0),
    ('factory', 'Factory', 'military', 5, 'military.5', 1800, 200, 4, 0),
    ('vehicle_plant', 'Vehicle Plant', 'military', 5, 'military.5', 1800, 200, 4, 0),
    ('airfield', 'Airfield', 'military', 5, 'military.6', 1800, 200, 6, 0),
    ('spaceport', 'Spaceport', 'military', 10, '', 2500, 300, 8, 0),
]
# Buildings and units that may be built from another age than the one their stats and look are
# of (`first_age_id` stays that age). Task 130 (owner, 2026-11-23): the spaceport opens in the
# information age with satellites and space probes. Task 155 (owner, 2026-11-25): the own star
# system is reached in the fusion age, with the transport that founds colonies on its other
# planets and the ground battery that answers ships in orbit; the warships come later. Task 214
# (owner, 2026-12-06: "survey ships first, then corvettes, then frigates"; the fusion age keeps
# only the view of the home system): the survey ship on reaching the spacefaring age (key
# `starfaring`, travel opens; it was the starfaring age, key `expansion`), the corvette there
# behind that age's military research; the space frigate (in the fusion age since task 155) on
# reaching the starfaring age (key `expansion`), the space cruiser there behind that age's
# military research (SHIP_RESEARCH); the battleship stays in the age of abundance.
BUILDABLE_FROM = {'spaceport': 'information', 'transport_ship': 'fusion', 'ground_battery': 'fusion'}
SHIP_RESEARCH = {'corvette': 'tech.military.11', 'space_cruiser': 'tech.military.12'}
# line, producer (switch at age 5), steps key:name:age
LINES = [
    ('infantry', 'barracks', 'spearman:Spearmen:0|hoplite:Hoplites:1|pikeman:Pikemen:2|musketeer:Musketeers:3|fusilier:Fusiliers:4|rifleman:Riflemen:5|infantry:Infantry:6|assault_infantry:Assault Infantry:7|combat_robot:Combat Robots:8|exo_trooper:Exo-Troopers:9|marine:Marines:10|shock_marine:Shock Marines:12'),
    ('ranged', 'barracks', 'slinger:Slingers:0|archer:Archers:1|crossbowman:Crossbowmen:2|arquebusier:Arquebusiers:3|light_infantry:Light Infantry:4|machine_gunner:Machine Gunners:5|heavy_machine_gunner:Heavy Machine Gunners:6|gun_drone:Gun Drones:7|pulse_gunner:Pulse Gunners:9|beam_trooper:Beam Troopers:11'),
    ('anti_armour', 'barracks', 'anti_tank_rifleman:Anti-Tank Riflemen:5|bazooka_team:Bazooka Teams:6|missile_team:Missile Teams:7|railgun_team:Railgun Teams:9'),
    ('scout', 'barracks', 'scout:Scouts:0|ranger:Rangers:4|recon_drone:Recon Drones:7'),
    ('medic', 'barracks', 'medic:Medics:5'),
    ('light_mounted', 'stable,vehicle_plant', 'horseman:Horsemen:1|light_cavalry:Light Cavalry:2|hussar:Hussars:3|dragoon:Dragoons:4|armoured_car:Armoured Cars:5|scout_car:Scout Cars:6|hovercraft:Hovercraft:8|grav_skimmer:Grav Skimmers:10'),
    ('heavy_mounted', 'stable,vehicle_plant', 'cataphract:Cataphracts:1|knight:Knights:2|cuirassier:Cuirassiers:3|lancer:Lancers:4|light_tank:Light Tanks:5|tank:Tanks:6|main_battle_tank:Main Battle Tanks:7|robot_tank:Robot Tanks:8|fusion_tank:Fusion Tanks:9|grav_tank:Grav Tanks:11'),
    ('siege', 'siege_workshop,factory', 'catapult:Catapults:1|trebuchet:Trebuchets:2|bombard:Bombards:3|cannon:Cannons:4|field_gun:Field Guns:5|howitzer:Howitzers:6|rocket_artillery:Rocket Artillery:7|railgun_battery:Railgun Batteries:9'),
    ('anti_air', 'factory', 'flak_gun:Flak Guns:6|missile_launcher:Missile Launchers:7|laser_battery:Laser Batteries:9'),
    ('supply', 'siege_workshop,factory', 'supply_wagon:Supply Wagons:2|supply_truck:Supply Trucks:5'),
    ('repair', 'factory', 'repair_drone:Repair Drones:7'),
    # Warships and starships are classes that coexist (task 92, SHIP_CLASSES): each member
    # upgrades from the one before it in its own class only. Members marked `late` are defined
    # after every other generated definition, so the ids of earlier content stay stable.
    ('warship', 'dock', 'trireme:Triremes:1|war_galley:War Galleys:2|carrack:Carracks:3|frigate:Frigates:4|ship_of_the_line:Men-of-War:4:late|ironclad:Ironclads:5|destroyer:Destroyers:6|dreadnought:Dreadnoughts:6:late|missile_cruiser:Missile Cruisers:7|drone_cruiser:Drone Cruisers:8|hover_frigate:Hover Frigates:9'),
    ('fighter', 'airfield', 'biplane:Biplanes:5|fighter:Fighters:6|jet_fighter:Jet Fighters:7|drone_fighter:Drone Fighters:8|interceptor:Interceptors:9'),
    ('bomber', 'airfield', 'bomber:Bombers:6|strategic_bomber:Strategic Bombers:7|drone_bomber:Drone Bombers:8'),
    # Task 119: one class of rotorcraft; each member replaces the one before it. Defined late so
    # the ids of earlier content stay stable.
    ('rotorcraft', 'airfield', 'attack_helicopter:Attack Helicopters:6:late|gunship_helicopter:Gunship Helicopters:7:late|hover_gunship:Hover Gunships:8:late'),
    # The survey ship has a line of its own, so the corvette never supersedes it (task 73).
    ('survey', 'spaceport', 'survey_ship:Survey Ship:10'),
    ('starship', 'spaceport', 'corvette:Corvettes:10|space_frigate:Space Frigates:11|space_cruiser:Space Cruisers:11|battleship:Battleships:12'),
    ('civilian', 'city', 'citizen:Citizens:0|worker_drone:Worker Drones:8'),
    ('scholar', 'university', 'scholar:Scholars:1'),
    ('merchant', 'market', 'merchant:Merchants:0'),
    ('caravan', 'market', 'caravan:Caravans:1|freight_wagon:Freight Wagons:4|lorry:Lorries:6|cargo_drone:Cargo Drones:8'),
    ('priest', 'temple', 'priest:Priests:1'),
    ('transport', 'spaceport', 'transport_ship:Transport Ships:10'),
]
# Task 92 (owner, 2026-11-18; docs/unit-series.md): the class of each warship and starship.
# A class is a series of its own (its `ui_group`): a later member retires only the members
# of its class, so frigates, line ships and the others are built side by side.
SHIP_CLASSES = {
    'trireme': 'frigate', 'war_galley': 'frigate', 'frigate': 'frigate', 'hover_frigate': 'frigate',
    'destroyer': 'destroyer',
    'carrack': 'line_ship', 'ship_of_the_line': 'line_ship', 'ironclad': 'line_ship', 'dreadnought': 'line_ship',
    'missile_cruiser': 'strike_ship', 'drone_cruiser': 'strike_ship',
    'corvette': 'corvette', 'space_frigate': 'space_frigate', 'space_cruiser': 'space_cruiser',
    'battleship': 'battleship',
}
# Sea classes, base values before the age scale: hit points, damage, reload (ticks), reach and
# dead zone (tiles), speed, price. Frigates are the fast, cheap escorts that fight close in;
# destroyers the same with a gun against aircraft (DESTROYER_AA); line ships carry heavy guns at
# long reach with a dead zone; strike ships reach farthest and are fragile.
SEA_CLASSES = {
    'frigate': (240, 18, 20, 5, 0, 2400, {'timber': 56, 'metal': 28}),
    'destroyer': (240, 18, 20, 5, 0, 2400, {'timber': 56, 'metal': 28}),
    'line_ship': (600, 36, 40, 12, 3, 1400, {'timber': 160, 'metal': 80}),
    'strike_ship': (360, 40, 40, 15, 4, 1800, {'timber': 120, 'metal': 120}),
}
# Reach (tiles) of members that shoot farther than their class's first.
SEA_REACH = {'ironclad': 13, 'dreadnought': 14, 'drone_cruiser': 16}
# The destroyer's second gun, at aircraft: damage, reach (tiles), reload (ticks), before the scale.
DESTROYER_AA = (20, 6, 20)
# Space classes as built (no age scale): hit points, armour, main weapon (damage class, damage,
# reach and dead zone in tiles, reload), speed, price, population, squads carried. Kinetic is the
# anti-ship gun (full against shields, 40 % against craft), energy the point defence (full
# against craft, half against shields). The corvette carries a light kinetic gun: it beats the
# frigate, the frigate's point defence beats the orbital craft, and the craft beat the corvette
# and the big ships, whose kinetic guns do little to them. No class has a dead zone: in orbit two
# ships are measured to each other where they hold the orbit, at the planet's marker.
SPACE_CLASSES = {
    'corvette': (800, 3, ('kinetic', 45, 6, 0, 15), 3600, {'metal': 300, 'energy': 150}, 1, 1),
    'space_frigate': (1300, 5, ('energy', 40, 7, 0, 10), 3200, {'metal': 450, 'energy': 200}, 2, 2),
    'space_cruiser': (2000, 6, ('kinetic', 120, 10, 0, 40), 2600, {'metal': 700, 'energy': 300}, 2, 2),
    'battleship': (3600, 8, ('kinetic', 260, 13, 0, 60), 2000, {'metal': 1200, 'energy': 500}, 3, 2),
}
# Task 95: what each weapon throws, as the views draw it in flight (`et_weapon.projectile`;
# the simulation never reads it). Keyed by the armed type, or by (type, slot) for a second
# weapon. Every weapon with a reach needs a kind; melee weapons have none. How fast it flies is
# PROJECTILE_SPEED.
PROJECTILES = {
    'bld.city': 'arrow', 'bld.tower': 'arrow', 'bld.fort': 'arrow',
    'bld.bastion': 'shell', 'bld.bunker': 'bullet', 'bld.defence_turret': 'beam',
    'bld.star_fort': 'shell', 'bld.fortress': 'shell', 'bld.citadel': 'plasma',
    'bld.ground_battery': 'missile',
    'unit.musketeer': 'bullet', 'unit.fusilier': 'bullet', 'unit.rifleman': 'bullet',
    'unit.infantry': 'bullet', 'unit.assault_infantry': 'bullet', 'unit.combat_robot': 'bullet',
    'unit.exo_trooper': 'bullet', 'unit.marine': 'plasma', 'unit.shock_marine': 'plasma',
    'unit.slinger': 'stone', 'unit.archer': 'arrow', 'unit.crossbowman': 'bolt',
    'unit.arquebusier': 'bullet', 'unit.light_infantry': 'bullet', 'unit.machine_gunner': 'bullet',
    'unit.heavy_machine_gunner': 'bullet', 'unit.gun_drone': 'bullet', 'unit.pulse_gunner': 'plasma',
    'unit.beam_trooper': 'beam',
    'unit.anti_tank_rifleman': 'bullet', 'unit.bazooka_team': 'rocket', 'unit.missile_team': 'missile',
    'unit.railgun_team': 'railgun',
    'unit.armoured_car': 'bullet', 'unit.scout_car': 'bullet', 'unit.hovercraft': 'bullet',
    'unit.grav_skimmer': 'plasma',
    'unit.light_tank': 'shell', 'unit.tank': 'shell', 'unit.main_battle_tank': 'shell',
    'unit.robot_tank': 'shell', 'unit.fusion_tank': 'plasma', 'unit.grav_tank': 'beam',
    'unit.catapult': 'stone', 'unit.trebuchet': 'stone', 'unit.bombard': 'shell', 'unit.cannon': 'shell',
    'unit.field_gun': 'shell', 'unit.howitzer': 'shell', 'unit.rocket_artillery': 'rocket',
    'unit.railgun_battery': 'railgun',
    'unit.flak_gun': 'shell', 'unit.missile_launcher': 'missile', 'unit.laser_battery': 'beam',
    'unit.trireme': 'arrow', 'unit.war_galley': 'arrow', 'unit.carrack': 'shell', 'unit.frigate': 'shell',
    'unit.ship_of_the_line': 'shell', 'unit.ironclad': 'shell', 'unit.destroyer': 'shell',
    ('unit.destroyer', 1): 'bullet', 'unit.dreadnought': 'shell', 'unit.missile_cruiser': 'missile',
    'unit.drone_cruiser': 'missile', 'unit.hover_frigate': 'plasma',
    'unit.biplane': 'bullet', 'unit.fighter': 'bullet', 'unit.jet_fighter': 'missile',
    'unit.drone_fighter': 'missile', 'unit.interceptor': 'plasma',
    'unit.attack_helicopter': 'bullet', 'unit.gunship_helicopter': 'missile',
    'unit.hover_gunship': 'missile',
    # Task 120: the operator's weapon is its cloud's kamikaze drones.
    'unit.drone_operator': 'drone',
    'unit.bomber': 'shell', 'unit.strategic_bomber': 'shell', 'unit.drone_bomber': 'shell',
    'unit.survey_ship': 'beam', 'unit.corvette': 'railgun', 'unit.space_frigate': 'beam',
    'unit.space_cruiser': 'railgun', 'unit.battleship': 'plasma', 'unit.carrier': 'beam',
    'unit.orbital_fighter': 'missile', 'unit.orbital_bomber': 'missile',
    # Task 134: the satellite's interceptor fires a slug at what shares its orbit.
    'unit.satellite': 'railgun',
    # Bombardment from orbit (slot 1, `orbit_only`).
    ('unit.corvette', 1): 'missile', ('unit.space_frigate', 1): 'beam',
    ('unit.space_cruiser', 1): 'railgun', ('unit.battleship', 1): 'plasma',
    ('unit.orbital_bomber', 1): 'shell',
}

# Task 102 (owner, 2026-11-19): every projectile takes its flight time. The simulation lands a
# shot `distance / projectile_speed` after it is fired (milli-tiles per game second; 0 hits at
# once) and the views draw the flight over exactly that time. By kind: arrows, bolts and stones
# slow enough to watch on their arc; bullets fast (a few ticks over a rifle's reach); shells
# between; rockets and missiles at their motor's pace. Beams travel at the speed of light and a
# rail slug would cross the longest reach within a tick or two, so both hit at once (drawn as a
# line); a plasma bolt is a visible glowing charge, slower than a bullet.
PROJECTILE_SPEED = {
    'arrow': 15000, 'bolt': 20000, 'stone': 10000, 'bullet': 40000, 'shell': 24000,
    'rocket': 16000, 'missile': 20000, 'torpedo': 8000, 'beam': 0, 'plasma': 30000, 'railgun': 0,
    'drone': 4000,
}
# Weapons that fly at another speed than their kind, keyed like PROJECTILES. A howitzer lobs
# its shell high to fall on the target, slower than the flat shot of a tank or a naval gun.
PROJECTILE_SPEED_OF = {
    'unit.howitzer': 14000,
}

RESEARCH = [
    ('granary', 'income.food', 'agriculture:1:10|crop_rotation:3:15|food_processing:5:20'),
    ('lumber_mill', 'income.timber', 'carpentry:1:10|architecture:3:15|engineering:5:20'),
    ('smelter', 'income.metal', 'metallurgy:2:10|steel:4:15|alloys:6:20'),
    ('refinery', 'income.oil', 'cracking:5:15|petrochemistry:7:25'),
    ('fusion_plant', 'income.energy', 'plasma_containment:9:15|superconducting_grid:10:15|stellar_collectors:11:20'),
    ('university', 'income.knowledge', 'literacy:2:20|printing:3:20|scientific_method:4:20|research_institutes:6:20|supercomputers:8:20'),
    ('temple', '', 'religion:1:0|theology:3:0|philosophy:5:0'),
    # Task 227: the tower line gave `attrition_dealt` +25 % each; attrition is gone and each step
    # now sharpens the towers' own fire instead (`attack` +10 % for the `tower` tag, below).
    ('tower', '', 'militia_training:1:0|allegiance:2:0|patriotism:5:0|nationalism:7:0'),
    ('fort', '', 'fortification:2:0|bombardment:4:0|strategic_reserves:6:0'),
]
# Task 227: each step of the tower research line adds this share to the attack of every building
# tagged `tower` (tower, bastion, bunker, defence turret).
TOWER_ATTACK_PCT = 10
# Sight (docs/database.md "Sight"). Tiles; the generator writes milli-tiles.
ORBIT_ALTITUDE = 8      # tiles above the ground at which ships hold orbit (as drawn)
ARMED_SIGHT_PCT = 150   # an armed building sees this share of its weapon's maximum range
SATELLITE_SIGHT = 96
# Task 130: the satellite comes with the spaceport in the information age.
SATELLITE_AGE = 'information'
SATELLITE_PRICES = {'metal': 150, 'oil': 100}
# Siege cannot depress its aim onto what stands beside it (task 71): units that close in are
# safe from it, so cavalry and sallies answer siege.
SIEGE_DEAD_ZONE = 3000
# Hull size class of each spacecraft: its sight grows with it.
SHIP_SIZE = {'survey_ship': 1, 'corvette': 1, 'space_frigate': 2, 'space_cruiser': 3, 'battleship': 4,
             'transport_ship': 2, 'carrier': 4, 'space_freighter': 2, 'orbital_fighter': 0, 'orbital_bomber': 0}


def ground_sight_cap(age):
    """The farthest a ground unit sees in an age (the scout of that age)."""
    return 11 if age < 4 else 12 if age < 7 else 14


def ship_sight(key):
    """Ships see from their orbital height: twice the altitude, three tiles per size class, a
    survey ship eight more."""
    return (2 * ORBIT_ALTITUDE + 3 * SHIP_SIZE[key] + (8 if key == 'survey_ship' else 0)) * 1000


def unit_sight(line, key, age, reach):
    """Base sight of a unit by its role (milli-tiles)."""
    if line in ('starship', 'survey', 'transport'):
        return ship_sight(key)
    tiles = {'civilian': 4, 'scholar': 5, 'merchant': 5, 'caravan': 5, 'priest': 5, 'medic': 5,
             'repair': 6, 'supply': 5, 'light_mounted': 8, 'heavy_mounted': 7, 'siege': 5}.get(line)
    if line == 'scout':
        tiles = ground_sight_cap(age)
    elif line == 'infantry':
        tiles = 5 if reach == 0 else 6
    elif line in ('ranged', 'anti_armour', 'anti_air'):
        tiles = max(6, reach // 1000 + 1)
    elif line == 'warship':
        # A warship sees at least as far as it shoots.
        tiles = max(8 + age // 3, reach // 1000)
    elif line == 'rotorcraft':
        tiles = 10
    elif line in ('fighter', 'bomber'):
        tiles = 13 if 'drone' in key else 12
    return tiles * 1000


def building_sight(age, size, reach=0):
    """Base sight of a building: one tile beyond any ground unit of its first age, half a tile per
    tile of footprint, and for an armed building at least its weapon's reach times the ratio."""
    return max((ground_sight_cap(age) + 1) * 1000 + size * 500, reach * ARMED_SIGHT_PCT // 100)


# Existing technologies that extend sight, and the range (with sight) of towers and cities.
SIGHT_TECHS = [
    ('tech.military.2', 'los', 1000, 'add', 'infantry'),      # Drill: pickets and lookouts
    ('tech.science.2', 'range', 1000, 'add', 'tower'),        # Mathematics: ballistics
    ('tech.science.2', 'los', 1500, 'add', 'tower'),
    ('tech.science.2', 'range', 1000, 'add', 'city'),
    ('tech.science.2', 'los', 1500, 'add', 'city'),
    ('tech.science.3', 'los', 2000, 'add', 'ship'),           # Astronomy: navigation
    ('tech.science.4', 'los', 15, 'pct', None),               # Optics: spyglasses
    ('tech.science.7', 'los', 20, 'pct', 'building'),         # Electronics: radar
    ('tech.science.7', 'los', 20, 'pct', 'aircraft'),
    ('tech.military.8', 'los', 15, 'pct', 'military'),        # Network Warfare: sensors
    ('tech.military.10', 'los', 25, 'pct', 'starship'),       # Orbital Doctrine: orbital sensors
]
# How far a woodcutter's camp or a mine draws from its node terrain (milli-tiles). Seven
# tiles since task 71: at six, a town whose rock lay at the edge of its radius found no
# place for a mine and had no metal for the whole match.
NODE_REACH = 7000
SITES = {'farm': ('food', 1, '', 0), 'woodcutter_camp': ('timber', 0, 'forest', 10),
         'mine': ('metal', 0, 'mountain', 10), 'oil_well': ('oil', 3, '', 0),
         'university': ('knowledge', 7, '', 0), 'fusion_plant': ('energy', 0, '', 0)}


class Ref:
    def __init__(self, key, table='def'):
        self.key, self.table = key, table


def priced(amount, pct):
    """`amount` at `pct` percent, rounded to a tidy multiple of 5 (of 10 from 1 000)."""
    if pct == 100:
        return amount
    step = 5 if amount * pct < 100_000 else 10
    return max(step, (amount * pct + 50 * step) // (100 * step) * step)


def val(v):
    if isinstance(v, Ref):
        return f'(SELECT id FROM {v.table} WHERE key={val(v.key)})'
    if v is None:
        return 'NULL'
    if isinstance(v, str):
        return "'" + v.replace("'", "''") + "'"
    return str(v)


def generate():
    sql = [BEGIN, '-- Generated by db/content/generate.py; edit its tables, then regenerate.']
    positions = defaultdict(dict)
    prerequisites = []
    # Rows go to the top of `out`: the block itself, or `late` (written after every other
    # definition, task 92) while a late unit is generated.
    late, late_keys = [], set()
    out = [sql]
    # Task 209: the age whose PRICE_PCT each priced definition pays (units and technologies).
    price_age = {}
    # Task 214: the researches that pay RESEARCH_PRICE_PCT: the library's, and those named in
    # STEEP_RESEARCH.
    steep_research = set()
    def row(table, **columns):
        if table == 'entity_type' and columns.get('class') == 'unit':
            price_age[columns['id'].key] = AGES.index(columns['first_age_id'].key.split('.', 1)[1])
        out[-1].append(f"INSERT INTO {table}({','.join(columns)}) VALUES ({','.join(val(v) for v in columns.values())});")
    def definition(kind, key, name):
        row('def', kind=kind, key=key, name=name)
    def tag(key, *tags):
        for t in tags:
            row('def_tag', def_id=Ref(key), tag_id=Ref(t, 'tag'))
    def need(key, requirement, group=0):
        if key.startswith('tech.') and requirement.startswith('age.'):
            price_age[key] = AGES.index(requirement.split('.', 1)[1])
        prerequisites.append((key, requirement, group))
    produced = []
    def produce(producer, product, mode, page=''):
        # Stable five-column grids keep every authored palette position distinct.
        produced.append((producer, product, mode, page))
        slots = positions[producer, page]
        slot = slots.setdefault(product, len(slots))
        palette_page = page if slot < 15 else f'{page}_{slot // 15 + 1}'
        row('production', producer_type_id=Ref(producer), product_def_id=Ref(product), mode=mode,
            ui_page=palette_page, ui_col=slot % 5, ui_row=(slot % 15) // 5)
    def cost(key, prices, ramp=False):
        # A unit's or a technology's price rises with its age (task 209), a library research's
        # more steeply (task 214); a building's stays.
        table = RESEARCH_PRICE_PCT if key in steep_research else PRICE_PCT
        pct = table[price_age[key]] if key in price_age else 100
        for resource, amount in prices.items():
            row('cost', def_id=Ref(key), resource_id=Ref('res.' + resource), amount=priced(amount, pct),
                ramp=max(1, (max(1, amount * 2 // 100) * pct + 50) // 100) if ramp else 0)
    def modifier(key, stat, value, op='pct', target=None):
        fields = dict(source_def_id=Ref(key), stat_key=stat, op=op, value=value)
        if target:
            fields['target_tag_id'] = Ref(target, 'tag')
        row('modifier', **fields)
    def tech(key, name, age, building, ticks, prices, kind='upgrade', track='', level=0):
        definition('tech', key, name)
        row('tech', id=Ref(key), kind=kind, track=track, level=level, research_ticks=ticks)
        need(key, 'age.' + AGES[age])
        research.append((building, age, len(research), key, kind, track))
        if building == 'library' or key in STEEP_RESEARCH:
            steep_research.add(key)
        cost(key, prices)
    def weapon(key, damage, dc, reach, layers, cooldown=30, slot=0, **extra):
        kind = PROJECTILES.get((key, slot)) or (PROJECTILES.get(key) if slot == 0 else None)
        if reach > 0 and kind is None:
            raise SystemExit(f'{key} slot {slot}: a weapon with a reach needs a PROJECTILES kind')
        if kind is not None:
            extra['projectile'] = kind
            speed = PROJECTILE_SPEED_OF.get((key, slot), PROJECTILE_SPEED_OF.get(key) if slot == 0 else None)
            speed = PROJECTILE_SPEED[kind] if speed is None else speed
            if speed:
                extra['projectile_speed'] = speed
        row('et_weapon', entity_type_id=Ref(key), **({'slot': slot} if slot else {}), damage=damage,
            damage_class_id=Ref(dc, 'damage_class'), range_max=reach, cooldown_ticks=cooldown, **extra)
        which = f'entity_type_id={val(Ref(key))}' + (f' AND slot={slot}' if slot else '')
        for layer in layers:
            out[-1].append(f"INSERT INTO et_weapon_target(weapon_id,layer) VALUES ((SELECT id FROM et_weapon WHERE {which}),{val(layer)});")
    def upgrade(old, new, name, age, building, ticks, prices, kind='unit_upgrade'):
        key = 'tech.up.' + new.split('.', 1)[1]
        tech(key, 'Upgrade to ' + name, age, building, ticks * 2,
             {r: n * 2 for r, n in prices.items()}, kind)
        # Research the previous step first, including when production changes buildings.
        if old in upgrades:
            need(key, upgrades[old], 1)
        need(new, key, 1)
        row('tech_effect', tech_id=Ref(key), effect='upgrade_type', from_def_id=Ref(old), target_def_id=Ref(new))
        upgrades[new] = key
    upgrades = {}
    # Research palettes list techs by the age they need, then in authoring order.
    research = []
    # Oil is traversable land, but ordinary buildings explicitly require plain terrain.
    definition('terrain', 'ter.oil', 'Oil Deposit')
    row('terrain', id=Ref('ter.oil'), layer='ground', buildable=1, blocks_los=0)
    for movement in ('foot', 'wheeled', 'amphibious'):
        row('movement_class_terrain', movement_class_id=Ref(movement, 'movement_class'), terrain_id=Ref('ter.oil'), speed_pct=100)
    for style in ('one_world', 'many_worlds'):
        row('map_style_feature', map_style_id=Ref('map.' + style), feature_def_id=Ref('ter.oil'),
            region_kind='planet', pattern='per_player', coverage_pct=1,
            clumps_min=1, clumps_max=2, size_min=4, size_max=6, start_min_dist=8, start_max_dist=14)
    # Kinetic damage (task 75) is defined first: the cruiser's and battleship's guns use it.
    kinetic_damage(sql.append)
    row('tag', key='building', category='structure')
    row('tag', key='fort', category='structure')
    row('tag', key='tower', category='structure')
    # All definitions precede components that reference other generated types.
    for key, name, *_ in BUILDINGS:
        definition('entity_type', 'bld.' + key, name)
    building_variants = [('tower', [('bastion', 4), ('bunker', 6), ('defence_turret', 8)]),
                         ('fort', [('star_fort', 4), ('fortress', 6), ('citadel', 9)])]
    for _, steps in building_variants:
        for key, _ in steps:
            definition('entity_type', 'bld.' + key, key.replace('_', ' ').title())
    for site in SITES:
        if site != 'fusion_plant':
            definition('entity_type', auto_key(site), auto_name(site))
    for _, _, steps in sorted(LINES, key=lambda line: line[0] != 'civilian'):
        for step in steps.split('|'):
            key, name, _, *flags = step.split(':')
            if 'late' not in flags:
                definition('entity_type', 'unit.' + key, name)
    for key, name, page, age, track, hp, timber, size, limit in BUILDINGS:
        full = 'bld.' + key
        row('entity_type', id=Ref(full), **{'class': 'building'}, ui_group=page, hp=hp * (10 + age) // 10,
            armor=3, armor_class_id=Ref('structure', 'armor_class'), los=building_sight(age, size, 10000 if key in ('city', 'tower', 'fort') else 0), footprint_w=size, footprint_h=size,
            build_ticks=150 + 25 * age, ramp_mode='per_type', limit_scope='per_city' if limit else 'none',
            limit_count=limit, first_age_id=Ref('age.' + AGES[age]))
        tag(full, 'building', 'mechanical')
        need(full, 'age.' + BUILDABLE_FROM.get(key, AGES[age]))
        if track:
            need(full, 'tech.' + track, 1)
        prices = {'timber': timber}
        if age >= 2:
            prices['metal'] = timber // 2
        cost(full, prices, True)
        for builder in ('citizen', 'worker_drone'):
            produce('unit.' + builder, full, 'construct', page)
        row('et_producer', entity_type_id=Ref(full))
        rule = 'in_city_radius' if page == 'economic' and key != 'city' else 'in_own_territory'
        row('placement_rule', entity_type_id=Ref(full), rule=rule)
        if rule == 'in_city_radius':
            row('placement_rule', entity_type_id=Ref(full), rule='in_own_territory')
        row('placement_rule', entity_type_id=Ref(full), rule='on_terrain', ref_def_id=Ref('ter.oil' if key == 'oil_well' else 'ter.plain'))
        if key == 'dock':
            row('placement_rule', entity_type_id=Ref(full), rule='adjacent_terrain', ref_def_id=Ref('ter.coast'), distance=2000)
        if key == 'tower':
            tag(full, 'tower')
        if key in ('city', 'temple', 'fort', 'spaceport'):
            tag(full, key if key != 'spaceport' else 'production')
            row('et_territory', entity_type_id=Ref(full), is_city=int(key == 'city'),
                border_radius={'city': 40000, 'temple': 2000, 'fort': 14000, 'spaceport': 12000}[key],
                economic_radius=16000 if key == 'city' else 0, capturable=int(key == 'city'))
        if key in ('city', 'tower', 'fort'):
            weapon(full, 8 + age * 2, 'pierce' if age < 3 else 'explosive', 10000, ['ground', 'fluid'])
        if key == 'temple':
            row('et_keeper', entity_type_id=Ref(full), capacity=5)
        if key == 'city':
            row('et_container', entity_type_id=Ref(full), capacity=10, heals=1, adds_firepower=1)
        if key in SITES:
            resource, slots, terrain, maximum = SITES[key]
            row('et_gather_site', entity_type_id=Ref(full), resource_id=Ref('res.' + resource), slots_base=slots,
                slots_max=maximum or slots, slots_per_node=1 if terrain else 0, node_radius=NODE_REACH if terrain else 0,
                needs_node_terrain_id=Ref('ter.' + terrain) if terrain else None,
                self_income=40 if key == 'fusion_plant' else 0)
            tag(full, 'gather')
        if key in ('farm', 'market'):
            row('completion_bonus', entity_type_id=Ref(full), resource_id=Ref('res.food' if key == 'farm' else 'res.wealth'), amount=20)
    # Upgrade building components are copied explicitly by columns, never by rowid.
    def copy_components(old, new):
        for table, cols in {
            'et_producer': 'queue_limit,parallel,has_rally',
            'et_keeper': 'capacity',
            'et_territory': 'is_city,border_radius,economic_radius,capturable',
            'placement_rule': 'rule,ref_def_id,layer,distance',
            'et_gather_site': 'resource_id,slots_base,slots_per_node,slots_max,node_radius,needs_node_terrain_id,self_income',
        }.items():
            sql.append(f'INSERT INTO {table}(entity_type_id,{cols}) SELECT {val(Ref(new))},{cols} FROM {table} WHERE entity_type_id={val(Ref(old))};')
    for base, steps in building_variants:
        old = 'bld.' + base
        for key, age in steps:
            new = 'bld.' + key
            row('entity_type', id=Ref(new), **{'class': 'building'}, ui_group='military', hp=1500 * (10 + age) // 10,
                armor=5, armor_class_id=Ref('structure', 'armor_class'), los=building_sight(age, 2 if base == 'tower' else 6, 10000),
                footprint_w=2 if base == 'tower' else 6, footprint_h=2 if base == 'tower' else 6,
                build_ticks=150 + age * 25, first_age_id=Ref('age.' + AGES[age]), upgrades_from_id=Ref(old))
            tag(new, 'building', 'mechanical', base)
            need(new, 'age.' + AGES[age])
            copy_components(old, new)
            weapon(new, 12 + age * 2, 'energy' if age >= 8 else 'explosive', 10000, ['ground', 'fluid', 'air'] if age >= 8 else ['ground', 'fluid'])
            upgrade(old, new, key.replace('_', ' ').title(), age, old[4:], 150 + age * 25, {'timber': 150, 'metal': 75}, 'upgrade')
            for builder in ('citizen', 'worker_drone'):
                produce('unit.' + builder, new, 'construct', 'military')
            old = new
    for line, producer, steps in LINES:
        last = {}
        for step in steps.split('|'):
            key, name, age, *flags = step.split(':')
            age = int(age)
            full = 'unit.' + key
            # The series is the ship's class, or the line itself.
            series = SHIP_CLASSES.get(key, line)
            old = last.get(series)
            # A late member, and the member that upgrades from one, are written after every
            # other definition (its rows reference the late definition).
            late_step = 'late' in flags or old in late_keys
            out.append(late if late_step else sql)
            if 'late' in flags:
                late_keys.add(full)
                definition('entity_type', full, name)
            building = producer.split(',')[-1 if age >= 5 else 0]
            mounted = line in ('light_mounted', 'heavy_mounted')
            aircraft = line in ('fighter', 'bomber', 'rotorcraft')
            support = line in ('civilian', 'scholar', 'merchant', 'caravan', 'priest', 'medic', 'repair', 'supply')
            spacecraft = line in ('starship', 'survey', 'transport')
            mechanical = (mounted and age >= 5) or line in ('caravan', 'siege', 'anti_air', 'repair', 'supply', 'warship') or spacecraft or aircraft or 'drone' in key or 'robot' in key
            hp, attack, reach, speed, dc, ac, prices = 70, 7, 5000, 1200, 'pierce', 'flesh', {'food': 30, 'timber': 30}
            cooldown, dead_zone, armour, pop, squads = 30, 0, None, 2 if spacecraft else 1, 1 if age <= 10 else 2
            # Starship classes are given as built; everything else scales with its age.
            fixed = line == 'starship'
            if line == 'infantry':
                hp, attack, reach, speed = 100, 9, 0 if age <= 2 else 5000, 1250
                dc, ac = ('energy' if age >= 10 else 'bullet' if age >= 3 else 'melee'), 'plate' if age >= 1 else 'flesh'
                prices = {'food': 40, 'metal' if age >= 2 else 'timber': 20}
            elif line == 'ranged':
                reach = (5 + age * 2 // 13) * 1000
                dc = 'energy' if age >= 9 else 'bullet' if age >= 3 else 'pierce'
            elif line in ('anti_armour', 'anti_air'):
                hp, attack, reach, speed, dc = 70, 14, 6000, 1100, 'explosive'
                prices = {'food': 40, 'metal': 40}
            elif mounted:
                hp, attack, reach, speed, dc, ac = 160, 12, 4000 if age >= 5 else 0, 1600 if age >= 5 else 2200, 'explosive' if age >= 5 else 'melee', 'vehicle' if age >= 5 else 'plate'
                prices = {'food': 60, 'metal': 40}
                if age >= 5:
                    prices['oil'] = 20
            elif line == 'siege':
                hp, attack, reach, speed, dc, ac = 120, 30, (10 + age * 6 // 13) * 1000, 800, 'explosive', 'vehicle'
                prices = {'timber': 60, 'metal': 60}
                dead_zone = SIEGE_DEAD_ZONE
            elif line == 'warship':
                hp, attack, cooldown, tiles, dead, speed, prices = SEA_CLASSES[series]
                reach, dead_zone = SEA_REACH.get(key, tiles) * 1000, dead * 1000
                dc, ac = 'explosive' if age >= 3 else 'pierce', 'hull'
            elif line == 'rotorcraft':
                # Task 119: slow for an aircraft, short reach, anti-ground. The gunship's missiles
                # are explosive, which hurt tanks as bullets do not; the hover gunship is crewless.
                hp, attack, reach, speed, dc, ac = 110, 14, 4000, 2400, 'explosive' if age >= 7 else 'bullet', 'vehicle'
                cooldown = 20
                prices = {'metal': 70, 'oil': 35}
            elif aircraft:
                hp, attack, reach, speed, dc, ac = 150, 20, 5000, 4000, 'explosive' if line == 'bomber' else 'bullet', 'vehicle'
                prices = {'metal': 80, 'oil': 40}
            elif line == 'starship':
                hp, armour, (dc, attack, tiles, dead, cooldown), speed, prices, pop, squads = SPACE_CLASSES[series]
                reach, dead_zone, ac = tiles * 1000, dead * 1000, 'shield'
            elif line == 'survey':
                hp, attack, reach, speed, dc, ac = 400, 30, 8000, 3000, 'energy', 'shield'
                prices = {'metal': 200, 'energy': 100}
            elif line == 'transport':
                # Unarmed and roomy: it carries ground units between planets.
                hp, attack, reach, speed, dc, ac = 600, 0, 0, 2600, 'energy', 'shield'
                prices = {'metal': 240, 'energy': 80}
            elif line == 'caravan':
                step_index = [1, 4, 6, 8].index(age)
                hp, attack, reach, speed, ac = 90 + 40 * step_index, 0, 0, 1300 + 300 * step_index, 'vehicle'
                prices = {'food': 40, 'timber': 60} if age < 6 else {'food': 40, 'metal': 60, 'oil': 20}
            elif support:
                hp, attack, reach, speed = {'civilian': 40, 'scholar': 50, 'merchant': 50, 'priest': 35, 'medic': 60, 'repair': 45, 'supply': 120}[line], 2 if line == 'civilian' else 0, 0, {'priest': 1100, 'medic': 1400, 'repair': 2600, 'merchant': 1500}.get(line, 1300)
                prices = {'food': 20} if line == 'civilian' else {'wealth': 40}
            elif line == 'scout':
                speed, reach = 2200, 0
            scale = (lambda n: n) if fixed else lambda n: n * (100 + 15 * age) // 100
            prices = {r: scale(n) for r, n in prices.items()}
            ticks = min(500, 150 + 25 * age)
            if armour is None:
                armour = 2 if line == 'infantry' else age // 2
            row('entity_type', id=Ref(full), **{'class': 'unit'}, ui_group=series, hp=hp if support else scale(hp), armor=armour,
                armor_class_id=Ref(ac, 'armor_class'), los=unit_sight(line, key, age, reach),
                pop_cost=pop, build_ticks=ticks, ramp_mode='per_type', upgrades_from_id=Ref(old) if old else None,
                first_age_id=Ref('age.' + AGES[age]))
            tag(full, 'mechanical' if mechanical else 'biological', 'civilian' if line in ('civilian', 'scholar', 'merchant', 'caravan', 'priest') else 'military')
            role = 'vehicle' if mounted and age >= 5 else 'mounted' if mounted else 'aircraft' if aircraft else 'ship' if line == 'warship' else 'starship' if spacecraft else 'siege' if line == 'siege' else 'infantry' if not support else None
            if role:
                tag(full, role)
            if 'drone' in key:
                tag(full, 'drone')
            if not spacecraft:
                # Rides transports and starships between planets (orbital craft ride carriers).
                tag(full, 'passenger')
            movement = 'starship' if spacecraft else 'ship' if line == 'warship' else 'aircraft' if aircraft or line == 'repair' else 'wheeled' if mechanical and not line in ('civilian', 'scout') else 'foot'
            row('et_movement', entity_type_id=Ref(full), movement_class_id=Ref(movement, 'movement_class'), speed=speed)
            if attack:
                # Shore guns, artillery and bombers hit ships on the water too (task 92).
                layers = (['air'] if line in ('fighter', 'anti_air') else ['fluid', 'ground'] if line == 'warship'
                          else ['space', 'orbit'] if line in ('starship', 'survey')
                          else ['ground', 'fluid'] if line in ('siege', 'bomber') else ['ground'])
                weapon(full, scale(attack), 'melee' if line == 'civilian' else dc, reach, layers, 40 if line == 'civilian' else cooldown,
                       **({'range_min': dead_zone} if dead_zone else {}))
            if series == 'destroyer':
                damage, tiles, reload = DESTROYER_AA
                weapon(full, scale(damage), 'explosive', tiles * 1000, ['air'], reload, slot=1)
            if line == 'civilian':
                # Task 140: mending is free, so it is slow: a quarter of the building pace (the
                # full hit points in four build times); several builders add up.
                row('et_builder', entity_type_id=Ref(full), build_pct=100, repair_pct=25)
                for resource in ('food', 'timber', 'metal', 'oil'):
                    row('et_harvester', entity_type_id=Ref(full), resource_id=Ref('res.' + resource), amount=10)
            if line == 'scholar':
                row('et_harvester', entity_type_id=Ref(full), resource_id=Ref('res.knowledge'), amount=10)
            if line in ('merchant', 'caravan'):
                row('et_trader', entity_type_id=Ref(full), runs_routes=1, claims_nodes=0,
                    route_resource_id=Ref('res.wealth'), route_income=3 if line == 'merchant' else 6 + 3 * step_index)
            if line == 'caravan':
                need(full, 'tech.commerce.2')
            if line == 'priest':
                tag(full, 'clergy')
            if line in ('priest', 'medic', 'repair'):
                tag(full, 'healer')
                row('et_healer', entity_type_id=Ref(full), target_tag_id=Ref('mechanical' if line == 'repair' else 'biological', 'tag'),
                    hp_per_second=4 if line == 'priest' else 8, range=5000 if line == 'priest' else 3000,
                    energy_per_hp=int(line == 'medic'), can_convert=int(line == 'priest'))
                if line != 'repair':
                    row('et_energy', entity_type_id=Ref(full), max=100, regen_per_second=2)
            if line == 'supply':
                # Task 140: supply carts repair vehicles (mechanical) as the repair drone does, at
                # the priest's rate in the medieval age and the drone's rate from the industrial
                # age. (Their attrition relief went with attrition, task 227.)
                tag(full, 'healer')
                row('et_healer', entity_type_id=Ref(full), target_tag_id=Ref('mechanical', 'tag'),
                    hp_per_second=4 if age < 5 else 8, range=3000, energy_per_hp=0, can_convert=0)
                row('et_supply', entity_type_id=Ref(full))
            if spacecraft:
                # Carriers: a transport takes a company, every other starship one or two squads
                # (population, one unit each).
                row('et_container', entity_type_id=Ref(full), capacity=20 if line == 'transport' else squads,
                    accept_tag_id=Ref('passenger', 'tag'))
            need(full, 'age.' + BUILDABLE_FROM.get(key, AGES[age]))
            if key in SHIP_RESEARCH:
                need(full, SHIP_RESEARCH[key], 1)
            produce('bld.' + building, full, 'train', 'units')
            cost(full, prices, True)
            if old:
                upgrade(old, full, name, age, building, ticks, prices)
            last[series] = full
            out.pop()
    for key, like in LATER_AGES.items():
        full, ordinal = 'age.' + key, AGES.index(key)
        sql.append(f"INSERT INTO def(kind,key,name,sort) VALUES ('age',{val(full)},{val(age_name(ordinal))},{ordinal});")
        sql.append(f"INSERT INTO age(id,ordinal,era,map_scale,view_range,free_colonisation) SELECT {val(Ref(full))},"
                   f"{ordinal},era,map_scale,view_range,free_colonisation FROM age WHERE id={val(Ref('age.' + like))};")
    look = 'frame'
    for key in AGES:
        look = CONSTRUCTION_FROM.get(key, look)
        if look != 'frame':
            sql.append(f"UPDATE age SET construction={val(look)} WHERE id={val(Ref('age.' + key))};")
    for track, names in TRACKS.items():
        for level, name in enumerate(names.split('|'), 1):
            key = f'tech.{track}.{level}'
            resources = ('food', 'timber') if level == 1 else ('food', 'knowledge')
            tech(key, name, level - 1, 'library', 300 + 100 * level,
                 {r: 100 * (level + 1) for r in resources}, 'track', track, level)
            if level > 1:
                need(key, f'tech.{track}.{level - 1}', 1)
            if track == 'military':
                modifier(key, 'pop_cap', 25, 'add')
            elif track == 'civic':
                modifier(key, 'city_limit', 1, 'add')
                modifier(key, 'border_radius', 106, 'mul', 'city')
                modifier(key, 'economic_radius', 106, 'mul', 'city')
            elif track == 'commerce':
                modifier(key, 'commerce_cap', 40, 'add')
                modifier(key, 'caravan_limit', 1, 'add')
            else:
                modifier(key, 'research_time', -4)
    # Sight upgrades (docs/database.md "Sight"): technology, stat, value, op, tag.
    for key, stat, value, op, target in SIGHT_TECHS:
        modifier(key, stat, value, op, target)
    for age in range(1, len(AGES)):
        key = 'tech.age.' + AGES[age]
        pct = AGE_ADVANCE_PCT.get(AGES[age], 100)
        amount = 250 * age * pct // 100 * LATE_ADVANCE_PRICE_PCT.get(AGES[age], 100) // 100
        prices = {'food': amount}
        if age >= 2:
            prices['knowledge'] = amount
        tech(key, 'Advance to ' + age_name(age), age - 1, 'library', (600 + 200 * (age - 1)) * pct // 100, prices,
             'age', level=age)
        # An age advance needs all four track levels of its row, one prerequisite group each.
        for group, track in enumerate(TRACKS, 1):
            need(key, f'tech.{track}.{age}', group)
        row('tech_effect', tech_id=Ref(key), effect='set_age', target_def_id=Ref('age.' + AGES[age]))
        if AGES[age] in INCOME_STEP_PCT:
            for resource in BASE_RESOURCES:
                modifier(key, 'income.' + resource, INCOME_STEP_PCT[AGES[age]], 'mul')
            modifier(key, 'commerce_cap', INCOME_STEP_PCT[AGES[age]], 'mul')
        if AGES[age] in ADVANCE_RESEARCH_TIME_PCT:
            modifier(key, 'research_time', ADVANCE_RESEARCH_TIME_PCT[AGES[age]], 'mul')
        if AGES[age] in ADVANCE_ARMOUR:
            for target in ADVANCE_ARMOUR_TAGS:
                modifier(key, 'armor', ADVANCE_ARMOUR[AGES[age]], 'add', target)
    modifier('tech.age.abundance', 'cost.all', ABUNDANCE_COST_PCT, 'mul')
    for building, stat, entries in RESEARCH:
        previous = None
        for index, entry in enumerate(entries.split('|')):
            key, age, amount = entry.split(':')
            age, amount = int(age), int(amount)
            full = 'tech.' + key
            tech(full, key.replace('_', ' ').title(), age, building, 300 + age * 50,
                 {'wealth': 100 * (age + 1), 'knowledge': 50 * (age + 1)})
            if previous:
                need(full, previous, 1)
            if stat:
                modifier(full, stat, amount)
            if building == 'lumber_mill':
                modifier(full, 'build_time', -5 * (index + 1), target='building')
            elif building == 'temple':
                modifier(full, 'border_radius', 2000, 'add', 'temple')
                modifier(full, 'hp', 25, target='city')
            elif building == 'tower':
                modifier(full, 'attack', TOWER_ATTACK_PCT, target='tower')
            elif building == 'fort':
                modifier(full, 'border_radius', 3000, 'add', 'fort')
                modifier(full, 'range', 1000, 'add', 'fort')
                # Sight grows with range, so the fort still spots what it can hit.
                modifier(full, 'los', 1000 * ARMED_SIGHT_PCT // 100, 'add', 'fort')
            previous = full
    for site, (resource, slots, _, _) in SITES.items():
        if site == 'fusion_plant':
            continue
        old, new = 'bld.' + site, auto_key(site)
        base = next(b for b in BUILDINGS if b[0] == site)
        row('entity_type', id=Ref(new), **{'class': 'building'}, ui_group='economic', hp=base[5] * 18 // 10,
            armor=3, armor_class_id=Ref('structure', 'armor_class'), los=building_sight(8, base[7]), footprint_w=base[7], footprint_h=base[7],
            build_ticks=350, limit_scope='per_city' if base[8] else 'none', limit_count=base[8],
            upgrades_from_id=Ref(old), first_age_id=Ref('age.automation'))
        tag(new, 'building', 'mechanical', 'gather')
        copy_components(old, new)
        sql.append(f'UPDATE et_gather_site SET slots_base=0,slots_max=0,slots_per_node=0,self_income={10 * (slots or 10)} WHERE entity_type_id={val(Ref(new))};')
        upgrade(old, new, auto_name(site), 8, site, 350, {'metal': 200, 'knowledge': 200}, 'upgrade')
        need(new, 'age.automation')
        for builder in ('citizen', 'worker_drone'):
            produce('unit.' + builder, new, 'construct', 'economic')
    for key, age, ticks in [('continental_union', 8, 3000), ('unification', 10, 4000)]:
        tech('tech.' + key, key.replace('_', ' ').title(), age, 'library', ticks, {'knowledge': 1000}, 'project')
    row('tech_effect', tech_id=Ref('tech.unification'), effect='change_faction', target_def_id=Ref('race.human'))
    orbital_combat(definition, row, tag, need, produce, cost, weapon)
    orbit_units(definition, row, tag, need, produce, cost)
    jumps_and_inhibitors(definition, row, tag, need, produce, cost, tech, sql.append)
    big_ships_on_the_planet(row, tag, sql.append)
    automated_colonies(definition, row, tag, need, produce, cost, tech, sql.append)
    orbital_bombardment(weapon, sql.append)
    ground_stains(row)
    # Last: its definition takes the next id, so every earlier id (and existing hashes) stays.
    ascension(row, tech)
    # Task 92 after it: the late warships, then the building upgrades and the line ships' refits.
    sql.extend(late)
    unit_series(row, tag, tech, modifier, upgrade, sql.append)
    naval_manager(sql.append)
    market_trading(row, modifier, sql.append)
    alerts_and_detectors(definition, row, tag, need, produce, cost, tech)
    aircraft_take_off(row, sql.append)
    rotorcraft_hover(row, tag)
    drone_operator(definition, row, tag, need, produce, cost, weapon)
    capital_reveal(definition, row, tag, need, produce, cost, tech)
    armed_satellites(weapon)
    nuclear_reactor(definition, row, tag, need, produce, cost, sql.append)
    militia(definition, row, tag, need, weapon)
    fortifications(definition, row, tag, need, produce, cost, modifier)
    shields(definition, row, tag, need, cost, modifier, sql.append)
    shield_emitters(definition, row, tag, need, produce, cost)
    transport_research = sea_transports(definition, row, tag, need, produce, cost, upgrade, sql.append)
    sea_ship_sizes(row, sql.append)
    late_food(tech, need, modifier)
    space_centre(definition, row, tag, need, produce, cost)
    capital_succession(definition, row, tag)
    stellarator(definition, row, tech)
    inhibitor_fields(row, tech, need)
    research = [r for r in research if r[3] not in transport_research]
    # Library grid: one row per age, the advance in column 0 and the tracks in 1-4,
    # three ages per page. Other research is listed by the age it needs.
    grid_columns = ['age'] + list(TRACKS)
    for building, age, _, key, kind, track in sorted(research, key=lambda r: (r[1], r[2])):
        if kind in ('age', 'track'):
            page = 'research' if age < 3 else f'research_{age // 3 + 1}'
            row('production', producer_type_id=Ref('bld.' + building), product_def_id=Ref(key), mode='research',
                ui_page=page, ui_col=grid_columns.index(track or 'age'), ui_row=age % 3)
        else:
            produce('bld.' + building, key, 'research', 'projects' if kind == 'project' else 'research')
    # Task 147's research takes the next free place, so no earlier button moves.
    produce('bld.' + MINE_DETECTORS['building'], MINE_DETECTORS['key'], 'research', 'research')
    # Task 157's researches take the next free places at the city.
    for key, *_ in SHIELDS:
        produce('bld.' + SHIELD_RESEARCH_AT, key, 'research', 'research')
    # Task 167's upgrades take the next free places at the dock.
    for key in transport_research:
        produce('bld.dock', key, 'research', 'research')
    # Upgraded producers retain their whole palette, including subsequent upgrades.
    for base, steps in building_variants:
        for key, _ in steps:
            sql.append(f"INSERT OR IGNORE INTO production SELECT {val(Ref('bld.' + key))},product_def_id,mode,ui_page,ui_col,ui_row FROM production WHERE producer_type_id={val(Ref('bld.' + base))};")
        for i, (key, _) in enumerate(steps):
            for later, _ in steps[i + 1:]:
                sql.append(f"INSERT OR IGNORE INTO production SELECT {val(Ref('bld.' + later))},product_def_id,mode,ui_page,ui_col,ui_row FROM production WHERE producer_type_id={val(Ref('bld.' + key))};")
    # A successor building takes its predecessor's whole palette after its own (task 92): what
    # the old building trained and researched stays available to a player who skipped it.
    for old, new, *_ in BUILDING_SUCCESSORS:
        own = {product for producer, product, _, _ in produced if producer == 'bld.' + new}
        for producer, product, mode, page in list(produced):
            if producer == 'bld.' + old and product not in own and product != 'tech.up.' + new:
                own.add(product)
                produce('bld.' + new, product, mode, page)
    for site in SITES:
        if site != 'fusion_plant':
            sql.append(f"INSERT INTO production SELECT {val(Ref(auto_key(site)))},product_def_id,mode,ui_page,ui_col,ui_row FROM production WHERE producer_type_id={val(Ref('bld.' + site))};")
    for key, requirement, group in prerequisites:
        row('prerequisite', def_id=Ref(key), requires_def_id=Ref(requirement), alt_group=group)
    sql.extend(star_sql(val))
    sql.append(END)
    return '\n'.join(sql)


# Task 214: the orbital craft and their carrier come in the starfaring age (key `expansion`)
# with the space frigate, whose point defence answers them; in the Spacefaring age before it
# nothing would (the fight matrix). The ground battery stays in the Spacefaring age.
ORBITAL_CRAFT_AGE = 'expansion'


def orbital_combat(definition, row, tag, need, produce, cost, weapon):
    """Task 58: orbital craft trained at the airfield, the carrier that takes them between planets
    and the ground battery that fires on ships in orbit. Defined after every other generated
    definition so the ids of earlier content stay stable."""
    age = AGES.index('starfaring')
    craft_age = Ref('age.' + ORBITAL_CRAFT_AGE)
    # key, name, hp, armor, speed, climb ticks, build ticks, prices
    craft = [('orbital_fighter', 'Orbital Fighters', 420, 4, 5000, 100, 400, {'metal': 220, 'energy': 80}),
             ('orbital_bomber', 'Orbital Bombers', 520, 4, 4000, 120, 450, {'metal': 260, 'energy': 100})]
    for key, name, *_ in craft:
        definition('entity_type', 'unit.' + key, name)
    definition('entity_type', 'unit.carrier', 'Carriers')
    definition('entity_type', 'bld.ground_battery', 'Ground Battery')
    for key, name, hp, armor, speed, climb, ticks, prices in craft:
        full = 'unit.' + key
        row('entity_type', id=Ref(full), **{'class': 'unit'}, ui_group=key, hp=hp, armor=armor,
            armor_class_id=Ref('vehicle', 'armor_class'), los=ship_sight(key), pop_cost=1, build_ticks=ticks,
            ramp_mode='per_type', first_age_id=craft_age)
        tag(full, 'mechanical', 'military', 'aircraft', 'orbital_craft')
        row('et_movement', entity_type_id=Ref(full), movement_class_id=Ref('aircraft', 'movement_class'),
            speed=speed, climb_ticks=climb)
        if key == 'orbital_fighter':
            # Dogfights: air units in the atmosphere, ships and craft in orbit or in space.
            weapon(full, 40, 'explosive', 5000, ['air', 'orbit', 'space'], 20)
        else:
            weapon(full, 30, 'explosive', 4000, ['orbit', 'space'], 40)
            # Strikes the ground below its orbit, like a starship's bombardment.
            weapon(full, 90, 'explosive', 8000, ['ground'], 60, slot=1, orbit_only=1)
        need(full, 'age.' + ORBITAL_CRAFT_AGE)
        produce('bld.airfield', full, 'train', 'units')
        cost(full, prices, True)
    full = 'unit.carrier'
    row('entity_type', id=Ref(full), **{'class': 'unit'}, ui_group='carrier', hp=2000, armor=6,
        armor_class_id=Ref('shield', 'armor_class'), los=ship_sight('carrier'), pop_cost=2, build_ticks=500,
        ramp_mode='per_type', first_age_id=craft_age)
    tag(full, 'mechanical', 'military', 'starship')
    row('et_movement', entity_type_id=Ref(full), movement_class_id=Ref('starship', 'movement_class'), speed=2400)
    weapon(full, 25, 'energy', 6000, ['space', 'orbit'], 30)
    # Ten craft in its hangar, launched into the orbit it holds.
    row('et_container', entity_type_id=Ref(full), capacity=10, accept_tag_id=Ref('orbital_craft', 'tag'),
        launches=1)
    need(full, 'age.' + ORBITAL_CRAFT_AGE)
    produce('bld.spaceport', full, 'train', 'units')
    cost(full, {'metal': 700, 'energy': 300}, True)
    full = 'bld.ground_battery'
    row('entity_type', id=Ref(full), **{'class': 'building'}, ui_group='military', hp=2400, armor=5,
        armor_class_id=Ref('structure', 'armor_class'), los=building_sight(age, 3, 14000), footprint_w=3, footprint_h=3,
        build_ticks=150 + 25 * age, ramp_mode='per_type', first_age_id=Ref('age.starfaring'))
    tag(full, 'building', 'mechanical')
    need(full, 'age.' + BUILDABLE_FROM['ground_battery'])
    cost(full, {'metal': 400, 'energy': 200}, True)
    for builder in ('citizen', 'worker_drone'):
        produce('unit.' + builder, full, 'construct', 'military')
    row('placement_rule', entity_type_id=Ref(full), rule='in_own_territory')
    row('placement_rule', entity_type_id=Ref(full), rule='on_terrain', ref_def_id=Ref('ter.plain'))
    # Fires on enemy ships and craft in the orbit above it, measured to their ground subpoint.
    weapon(full, 150, 'explosive', 14000, ['orbit'], 30)


def orbit_units(definition, row, tag, need, produce, cost):
    """Task 68: the space freighter that runs trade routes between cities of two planets, and
    the satellite that watches a planet from the orbit it is launched into. Defined last so the
    ids of earlier content stay stable."""
    row('tag', key='orbit_bound', category='movement')
    definition('entity_type', 'unit.space_freighter', 'Space Freighters')
    definition('entity_type', 'unit.satellite', 'Satellites')
    full = 'unit.space_freighter'
    row('entity_type', id=Ref(full), **{'class': 'unit'}, ui_group='space_freighter', hp=500, armor=3,
        armor_class_id=Ref('shield', 'armor_class'), los=ship_sight('space_freighter'), pop_cost=2,
        build_ticks=450, ramp_mode='per_type', first_age_id=Ref('age.starfaring'))
    tag(full, 'mechanical', 'civilian')
    row('et_movement', entity_type_id=Ref(full), movement_class_id=Ref('starship', 'movement_class'), speed=2800)
    # Like the caravan's route: income per arrival by route length, here measured in the system plane.
    row('et_trader', entity_type_id=Ref(full), runs_routes=1, claims_nodes=0,
        route_resource_id=Ref('res.wealth'), route_income=8)
    need(full, 'age.starfaring')
    produce('bld.spaceport', full, 'train', 'units')
    cost(full, {'metal': 260, 'energy': 60}, True)
    full = 'unit.satellite'
    row('entity_type', id=Ref(full), **{'class': 'unit'}, ui_group='satellite', hp=150, armor=0,
        armor_class_id=Ref('shield', 'armor_class'), los=SATELLITE_SIGHT * 1000, pop_cost=1,
        build_ticks=300, ramp_mode='per_type', first_age_id=Ref('age.starfaring'))
    tag(full, 'mechanical', 'orbit_bound')
    row('et_movement', entity_type_id=Ref(full), movement_class_id=Ref('starship', 'movement_class'), speed=1500)
    # Task 130: launched from the information age on, so it is paid in oil (energy came in the
    # fusion age then, in the automation age since task 146); its stats and look stay those of
    # the starfaring age.
    need(full, 'age.' + SATELLITE_AGE)
    produce('bld.spaceport', full, 'train', 'units')
    cost(full, SATELLITE_PRICES, True)
    for key, planet, system in (('unit.space_freighter', 300, 35), ('unit.satellite', 220, 25)):
        row('et_view_scale', entity_type_id=Ref(key), planet_pct=planet, system_pct=system)


# Task 70: routes and jumps (docs/database.md "Routes and jumps").
# Ticks a ship charges at its system's edge before a jump, by hull size class (6 to 12 s);
# a type without a value takes `space.jump_charge_ticks`.
JUMP_CHARGE = {1: 120, 2: 160, 3: 200, 4: 240}
# How much longer an enemy jump inhibitor makes a ship's charge, percent.
INHIBITOR_CHARGE_PCT = 50
# Task 104: the fixed blow an enemy jump inhibitor deals each enemy ship that jumps into its
# star system (hit points, not through the armour table). It destroys the light hulls (space
# freighter 500, corvette 800, survey ship 1000); frigate 1300 and transport 1500 arrive with a
# quarter to a third left, cruiser and carrier 2000 with half, battleship 3600 with 72 %.
INHIBITOR_ARRIVAL_DAMAGE = 1000
# Task 111: the blow strikes only a ship that arrives within this distance (milli-tiles of the
# system's plane) of the inhibitor's planet. 12 tiles: twice the orbit hold (`space.orbit_reach`,
# 6 tiles) and as far as the planet's moons (10 to 12 tiles out), so the planet's orbit and its
# near space are covered; under the 16 tiles between the outermost orbit and the system's edge,
# so a ship that arrives at the edge is never struck; and well under half the gap between
# neighbouring planet orbits (they grow 1.4 to 1.9 times outward, the outermost at 240 tiles), so
# a ship may jump in beside another planet of the system.
INHIBITOR_ARRIVAL_RADIUS = 12_000
# Task 118: the age the jump inhibitor comes in (it was starfaring until then).
INHIBITOR_AGE = 'expansion'
# Task 257 (owner, 2026-12-22): the inhibitor holds a field around its planet (milli-tiles of the
# system's plane), widened by two researches at the inhibitor; its tiers are planetary, wider orbit
# and solar. As built (planetary) it covers the planet and its orbit: ships hold within `space.orbit_reach` (6 tiles) of the planet, the largest hull reaches
# a little over 2 tiles from there in the system view, so 8 tiles. The wider-orbit field is the
# arrival strike's 12 tiles (the planet's moons too). The solar field is wider than any
# system (rims at about 256 tiles from the star, the outermost planet at 240), so its boundary is
# the system's edge.
INHIBITOR_FIELD_RADIUS = 8_000
INHIBITOR_FIELD_RESEARCH = [
    # key, name, age, field radius it gives, the research it needs
    ('wider_orbit_inhibition', 'Wider Orbit Inhibition Field', 'abundance', INHIBITOR_ARRIVAL_RADIUS, None),
    ('solar_inhibition', 'Solar Inhibition Field', 'galactic', 1_000_000, 'wider_orbit_inhibition'),
]
# Spaceport research: key, name, age, the rule it enables.
ROUTE_RESEARCH = [
    ('enhanced_sensors', 'Enhanced Sensors', 'expansion', 'route_sensors'),
    ('interstellar_trade', 'Interstellar Trade', 'abundance', 'interstellar_trade'),
    ('automated_route_survey', 'Automated Route Survey', 'galactic', 'route_survey'),
]


def jumps_and_inhibitors(definition, row, tag, need, produce, cost, tech, emit):
    """Task 70: jump charge times of the ships, the jump inhibitor that holds enemy ships in its
    star system, and the spaceport research that reveals routes and opens interstellar trade.
    Defined last so the ids of earlier content stay stable."""
    for key, size in SHIP_SIZE.items():
        if size in JUMP_CHARGE:
            emit(f"UPDATE et_movement SET jump_charge_ticks={JUMP_CHARGE[size]} WHERE entity_type_id={val(Ref('unit.' + key))};")
    # Its sight and build time stay those of the starfaring age, where it was first defined;
    # since task 118 it comes in the expansion age (owner, issue #3: no inhibitor before a
    # player can travel between the stars).
    age = AGES.index('starfaring')
    full = 'bld.jump_inhibitor'
    definition('entity_type', full, 'Jump Inhibitor')
    row('entity_type', id=Ref(full), **{'class': 'building'}, ui_group='military', hp=3000, armor=5,
        armor_class_id=Ref('structure', 'armor_class'), los=building_sight(age, 3), footprint_w=3, footprint_h=3,
        build_ticks=150 + 25 * age, ramp_mode='per_type', first_age_id=Ref('age.' + INHIBITOR_AGE))
    tag(full, 'building', 'mechanical')
    need(full, 'age.' + INHIBITOR_AGE)
    cost(full, {'metal': 500, 'energy': 300}, True)
    for builder in ('citizen', 'worker_drone'):
        produce('unit.' + builder, full, 'construct', 'military')
    row('placement_rule', entity_type_id=Ref(full), rule='in_own_territory')
    row('placement_rule', entity_type_id=Ref(full), rule='on_terrain', ref_def_id=Ref('ter.plain'))
    # It acts in the star system of the planet it stands on: its field around that planet, the
    # charge penalty in the whole system (task 257).
    row('et_inhibitor', entity_type_id=Ref(full), reach='system', field_radius=INHIBITOR_FIELD_RADIUS,
        charge_pct=INHIBITOR_CHARGE_PCT, arrival_damage=INHIBITOR_ARRIVAL_DAMAGE,
        arrival_radius=INHIBITOR_ARRIVAL_RADIUS)
    for key, name, age_key, rule in ROUTE_RESEARCH:
        age = AGES.index(age_key)
        full = 'tech.' + key
        tech(full, name, age, 'spaceport', 300 + age * 50,
             {'wealth': 100 * (age + 1), 'knowledge': 50 * (age + 1)})
        row('tech_effect', tech_id=Ref(full), effect='enable_rule', rule_key=rule)


# Task 72: starships 2-3 times their size in the planet view, in orbit and landed (owner,
# 2026-11-17; docs/database.md "Big starships on the planet"). Planet and system view scales
# (percent) by ship, in task 57's class order; orbital craft unchanged.
VIEW_SCALE = {
    'survey_ship': (200, 25), 'corvette': (210, 30), 'space_frigate': (230, 35),
    'space_freighter': (230, 35), 'transport_ship': (240, 40), 'space_cruiser': (260, 40),
    'carrier': (280, 45), 'battleship': (300, 50),
    'orbital_fighter': (300, 25), 'orbital_bomber': (320, 25),
}
# How far each starship's model reaches from its centre across or along, milli-tiles at its own
# size (checked against the models by rom-app's `landing_radius_is_the_drawn_hull`).
HULL_REACH = {
    'survey_ship': 1570, 'corvette': 1876, 'space_frigate': 2168, 'space_freighter': 2010,
    'transport_ship': 1940, 'space_cruiser': 3000, 'carrier': 2360, 'battleship': 4870,
}
# Share of a landed ship's footprint that must be ground (the rest may be water), percent.
LANDING_LAND_PCT = 20
# Height of a planet's orbit above its ground, milli-tiles (task 106); the planet view draws 8 tiles.
ORBIT_HEIGHT = 8000


def big_ships_on_the_planet(row, tag, emit):
    """Task 72: the planet view draws the starships 2-3 times their size; a landed ship covers
    the ground under its drawn hull (`et_movement.landing_radius`), which may not hold a building
    or a mountain (tag `no_landing`) and must be at least LANDING_LAND_PCT ground."""
    row('game_constant', key='space.landing_land_pct', value=LANDING_LAND_PCT, unit='%',
        note='least share of the tiles under a landed ship that must be ground; the rest may be water')
    row('game_constant', key='space.orbit_height', value=ORBIT_HEIGHT, unit='milli-tiles',
        note='height of the orbit above the ground; a shot between ground or air and orbit flies the hypotenuse of this and the ground distance')
    row('stat', key='landing_radius', scope='entity', note='milli-tiles of ground a landed ship covers around its tile')
    row('tag', key='no_landing', category='terrain')
    tag('ter.mountain', 'no_landing')
    for key, (planet, system) in VIEW_SCALE.items():
        if key == 'space_freighter':
            emit(f"UPDATE et_view_scale SET planet_pct={planet},system_pct={system} WHERE entity_type_id={val(Ref('unit.' + key))};")
        else:
            row('et_view_scale', entity_type_id=Ref('unit.' + key), planet_pct=planet, system_pct=system)
    for key, reach in HULL_REACH.items():
        radius = reach * VIEW_SCALE[key][0] // 100 // 100 * 100
        emit(f"UPDATE et_movement SET landing_radius={radius} WHERE entity_type_id={val(Ref('unit.' + key))};")


# Task 208 (owner, 2026-12-05: "Naval vessels sizes should be definetly bigger"): every sea ship
# is drawn larger on the planet (`et_view_scale.planet_pct`; its `system_pct` stays 100, it never
# goes to space), by size class: small early craft 1.5 times, sailing ships 2, steel ships about
# 3, late ships 3.2-3.6; a transport longer than a row of six of the vehicles it carries.
SEA_SHIP_SCALE = {
    'trireme': 150, 'war_galley': 150, 'cog': 150,
    'carrack': 200, 'fluyt': 200, 'frigate': 200, 'ship_of_the_line': 220,
    'ironclad': 300, 'troopship': 320, 'destroyer': 300, 'landing_ship': 350, 'dreadnought': 340,
    'missile_cruiser': 350, 'drone_cruiser': 360, 'hover_frigate': 320,
}
# Each sea ship model's length, bow to stern, milli-tiles at its own size (checked against the
# models by rom-app's `sea_hull_lengths_are_the_models`).
SEA_HULL_LENGTH = {
    'trireme': 3950, 'war_galley': 4040, 'cog': 3270, 'carrack': 3810, 'fluyt': 4120,
    'frigate': 4770, 'ship_of_the_line': 5500, 'ironclad': 4260, 'troopship': 4080,
    'destroyer': 4630, 'landing_ship': 4310, 'dreadnought': 5600, 'missile_cruiser': 4760,
    'drone_cruiser': 4630, 'hover_frigate': 5500,
}
# A sea ship's collision radius is this share of its drawn length (percent), so the larger ships
# keep apart, up to SEA_SHIP_RADIUS_MAX: troops must still come near enough to board a transport
# (`SHORE_REACH` plus `BOARD_SLACK` in rom-sim, 4 000 milli-tiles) past the push of its circle.
SEA_SHIP_RADIUS_PCT = 20
SEA_SHIP_RADIUS_MAX = 3000


def sea_ship_sizes(row, emit):
    """Task 208: the sea ships drawn at a believable size on the planet, and their collision
    radius grown with the drawn hull."""
    for key, planet in SEA_SHIP_SCALE.items():
        row('et_view_scale', entity_type_id=Ref('unit.' + key), planet_pct=planet, system_pct=100)
        drawn = SEA_HULL_LENGTH[key] * planet // 100
        radius = min(drawn * SEA_SHIP_RADIUS_PCT // 100 // 100 * 100, SEA_SHIP_RADIUS_MAX)
        emit(f"UPDATE entity_type SET radius={radius} WHERE id={val(Ref('unit.' + key))};")


# Task 73: automated colonies (docs/database.md "Automated colonies"). The colony's own wealth
# per income period, the share of what its sites earn by themselves that it adds as wealth
# (percent), and what its governor keeps standing in its area: site type and cap.
COLONY_INCOME = 30
COLONY_SITE_SHARE_PCT = 10
COLONY_SITES = [('auto_farm', 5), ('auto_woodcutter_camp', 5), ('auto_lab', 5)]
# The age of the colony and its research. Task 214 (owner, 2026-12-06): it came in the age of
# abundance, when nothing cost anything and there was no reason to build one; it comes in the
# spacefaring age (key `starfaring`).
COLONY_AGE = 'starfaring'
# How fast a colony builds its own sites, percent of a worker's pace.
COLONY_BUILD_PCT = 200
# What an automated site costs to build (owner, 2026-11-17: a governor must really wait when its
# owner cannot pay). A university upgraded to a lab still pays through the upgrade research.
AUTO_SITE_PRICES = {
    'auto_farm': {'metal': 200, 'timber': 100},
    'auto_woodcutter_camp': {'metal': 200, 'timber': 100},
    'auto_lab': {'metal': 300, 'knowledge': 150},
}


def automated_colonies(definition, row, tag, need, produce, cost, tech, emit):
    """Task 73: the automated colony (of the automation age since task 214), a city outside the
    city limit whose governor (rom-ai) keeps automated farms, woodcutter camps and research labs
    standing around it; the automated university is the Auto Lab; the orders that
    pause and resume a governor. Defined last so the ids of earlier content stay stable."""
    emit("INSERT INTO order_kind(key,needs,target,note) VALUES "
         "('pause_governor','colony','none','an automated colony''s governor stops placing and paying for sites; applied at once, the queue stays'), "
         "('resume_governor','colony','none','the governor of an automated colony works again; applied at once');")
    age = AGES.index(COLONY_AGE)
    research = 'tech.auto_colonies'
    tech(research, 'Automated Colonies', age, 'city', 300 + age * 50,
         {'wealth': 100 * (age + 1), 'knowledge': 50 * (age + 1)})
    full = 'bld.auto_colony'
    size = 5
    definition('entity_type', full, 'Automated Colony')
    row('entity_type', id=Ref(full), **{'class': 'building'}, ui_group='economic', hp=3000, armor=4,
        armor_class_id=Ref('structure', 'armor_class'), los=building_sight(age, size), footprint_w=size,
        footprint_h=size, build_ticks=150 + 25 * age, ramp_mode='per_type',
        first_age_id=Ref('age.' + COLONY_AGE))
    tag(full, 'building', 'mechanical', 'city')
    need(full, 'age.' + COLONY_AGE)
    need(full, research, 1)
    cost(full, {'metal': 400, 'energy': 200}, True)
    for builder in ('citizen', 'worker_drone'):
        produce('unit.' + builder, full, 'construct', 'economic')
    # A city for borders, supply and the economic radius its sites stand in; capturable.
    row('et_territory', entity_type_id=Ref(full), is_city=1, border_radius=24000,
        economic_radius=16000, capturable=1)
    row('et_producer', entity_type_id=Ref(full))
    # It builds its own sites, where it stands (a builder without movement).
    row('et_builder', entity_type_id=Ref(full), build_pct=COLONY_BUILD_PCT, repair_pct=100)
    row('et_colony', entity_type_id=Ref(full), resource_id=Ref('res.wealth'), income=COLONY_INCOME,
        site_share_pct=COLONY_SITE_SHARE_PCT)
    # Anywhere on land outside other players' borders (a city type under free colonisation).
    row('placement_rule', entity_type_id=Ref(full), rule='in_own_territory')
    row('placement_rule', entity_type_id=Ref(full), rule='on_terrain', ref_def_id=Ref('ter.plain'))
    for site, cap in COLONY_SITES:
        site = 'bld.' + site
        row('et_colony_site', colony_type_id=Ref(full), site_type_id=Ref(site), cap=cap)
        produce(full, site, 'construct', 'economic')
        # The colony research also unlocks its automated sites, beside their upgrade research.
        need(site, research, 1)
    for site, prices in AUTO_SITE_PRICES.items():
        cost('bld.' + site, prices)


# Task 75: orbital bombardment that flattens a town, and ground batteries that hold the ships
# off (owner, 2026-11-17; docs/database.md "Orbital bombardment"). Bombardment from orbit does
# kinetic damage: it breaks buildings and spares what is small and moves (percent of damage by
# armour class; a class not listed takes 100). The ground battery is armoured like a warship's
# hull, not like a building: kinetic and explosive damage do it no more than to anything else.
# (A new armour class would have changed how computer players weigh units against unseen
# enemies, an average over every armour class, and with it the duels of the early ages.)
KINETIC = {'structure': 300, 'flesh': 50, 'plate': 50, 'vehicle': 40}
# Each bombarding type's slot-1 weapon, from orbit onto the ground below (`orbit_only`): damage
# class, damage, reach (tiles of ground from its subpoint), reload (ticks), splash radius (tiles)
# and the share of the hit the splash does at its centre (percent, falling to nothing at the
# edge). The corvette stays light; the survey ship has none.
BOMBARDMENT = {
    'corvette': ('explosive', 60, 10, 60, 2, 50),
    'space_frigate': ('kinetic', 2000, 12, 100, 12, 100),
    'space_cruiser': ('kinetic', 2600, 13, 100, 14, 100),
    'battleship': ('kinetic', 3200, 14, 80, 16, 100),
    'orbital_bomber': ('kinetic', 300, 8, 80, 4, 100),
}
# The ground battery: hit points, armour class, and its weapon at the orbit above it: damage,
# reach (tiles of ground to a ship's subpoint) and reload (ticks). It outranges every
# bombardment of its age and the later ones.
BATTERY = {'hp': 9000, 'armour': 'hull', 'damage': 520, 'reach': 20, 'reload': 40}


def kinetic_damage(emit):
    """Task 75: the kinetic damage class and how much of it each armour class takes."""
    emit("INSERT INTO damage_class(key) VALUES ('kinetic');")
    for armour, pct in KINETIC.items():
        emit(f"INSERT INTO damage_matrix VALUES ({val(Ref('kinetic', 'damage_class'))},"
             f"{val(Ref(armour, 'armor_class'))},{pct});")


def orbital_bombardment(weapon, emit):
    """Task 75: area bombardment from orbit (`splash_radius`, `splash_pct`) for the starships
    from the frigate up and the orbital bomber, a light one for the corvette, and the ground
    battery that outranges and outdamages them. The starships' bombardment rows were
    hand-written after the generated block until task 75. Defined last so the ids of earlier
    content stay stable."""
    for key, (dc, damage, reach, reload, radius, pct) in BOMBARDMENT.items():
        full = 'unit.' + key
        if key == 'orbital_bomber':
            emit(f"UPDATE et_weapon SET damage={damage},damage_class_id={val(Ref(dc, 'damage_class'))},"
                 f"range_max={reach * 1000},cooldown_ticks={reload},"
                 f"splash_radius={radius * 1000},splash_pct={pct} "
                 f"WHERE entity_type_id={val(Ref(full))} AND orbit_only=1;")
        else:
            weapon(full, damage, dc, reach * 1000, ['ground'], reload, slot=1, orbit_only=1,
                   splash_radius=radius * 1000, splash_pct=pct)
    full = 'bld.ground_battery'
    sight = building_sight(AGES.index('starfaring'), 3, BATTERY['reach'] * 1000)
    emit(f"UPDATE entity_type SET hp={BATTERY['hp']},los={sight},"
         f"armor_class_id={val(Ref(BATTERY['armour'], 'armor_class'))} WHERE id={val(Ref(full))};")
    emit(f"UPDATE et_weapon SET damage={BATTERY['damage']},range_max={BATTERY['reach'] * 1000},"
         f"cooldown_ticks={BATTERY['reload']} WHERE entity_type_id={val(Ref(full))};")


# Task 80: what is destroyed on a planet leaves a stain on the ground (owner, 2026-11-17;
# docs/database.md "Ground stains"): it lasts STAIN_DAYS rotations of the planet
# (`world.day_ticks` each) and a surface keeps at most STAIN_CAP of them, the oldest going first.
STAIN_DAYS = 6
STAIN_CAP = 2000


def ground_stains(row):
    """Task 80: how long the stain of a destroyed building or unit lasts and how many a surface
    keeps. Presentation only: nothing in the simulation or the computer players reads them."""
    row('game_constant', key='world.stain_days', value=STAIN_DAYS, unit='days',
        note='a stain left where a building or unit was destroyed lasts this many world.day_ticks; presentation only')
    row('game_constant', key='world.stain_cap', value=STAIN_CAP, unit='stains',
        note='most stains a surface keeps; past it the oldest goes')


# Task 76: the ascension (owner, 2026-11-17; docs/ascension.md). Researched at the library once
# everything else there is; it lasts ASCENSION_DURATION_PCT of the player's last age advance.
ASCENSION_COST = {'knowledge': 10000, 'wealth': 10000}
ASCENSION_NOMINAL_TICKS = 7500          # 250 % of the last age advance (3 000 ticks) before modifiers
ASCENSION_DURATION_PCT = 250
DESCENT_RESEARCH_PCT = 90               # of the library's research costs, per resource it uses
DESCENT_OTHER_PCT = 15                  # of all library research costs, per other base resource
DESCENT_CITIZENS = 5                    # as many builders as a match starts with
AI_DESCEND_TICKS = 12000                # an ascended computer player comes back after ten minutes
# The galactic centre (Sagittarius A*, ICRS J2000): right ascension 17h45m40.04s, declination
# -29d00m28.1s. The celestial home lies in this direction from the middle of the match's stars,
# CELESTIAL_DISTANCE_PCT of the region's radius away (beyond it; distances on the star map are
# compressed anyway).
GALACTIC_CENTRE_RA_DEG = 266.416837
GALACTIC_CENTRE_DEC_DEG = -29.007810
CELESTIAL_DISTANCE_PCT = 150
CELESTIAL_PLANET_ORBIT = 6000           # system units from the black hole


# Task 235 (docs/ascended-play.md, section 4): the stellarator. Its square footprint is the
# smallest whose opening clears the widest land or air unit's model (the bomber, 4.0 tiles across
# and 2.2 high) and the tallest (the laser battery, 3.9 high): a clear circle 2.9 tiles in radius
# about a centre 2.0 tiles up, inside a knot reaching 4.0 tiles from it.
STELLARATOR_COOLDOWN = 0                # task 254: anytime, no wait
STELLARATOR_LINK_DAYS = 2
STELLARATOR_DIAL_TICKS = 100
STELLARATOR_FOOTPRINT = 8
STELLARATOR_OPENING_RADIUS = 2900       # milli-tiles
STELLARATOR_OPENING_HEIGHT = 2000       # milli-tiles, the opening's centre above the ground
STELLARATOR_SURVEY_AGE = 'galactic'     # the age of the automated route survey


def stellarator(definition, row, tech):
    """Task 235: the stellarator, a neutral building only the good places (no production row,
    no cost); `et_stellarator` marks it and gives its opening. Written after every other
    definition so earlier ids stay. And the spaceport research that finds every stellarator's
    address (owner, issue #235: an upgrade searches the gates and makes the address book), in the
    age and at the price of the automated route survey."""
    definition('entity_type', 'bld.stellarator', 'Stellarator')
    row('entity_type', id=Ref('bld.stellarator'), **{'class': 'building'}, ui_group='wonder', hp=10000,
        armor=10, armor_class_id=Ref('structure', 'armor_class'), los=0,
        footprint_w=STELLARATOR_FOOTPRINT, footprint_h=STELLARATOR_FOOTPRINT,
        # Its age is the last, where players ascend (every building has one: its looks by era).
        first_age_id=Ref('age.' + AGES[-1]))
    row('et_stellarator', entity_type_id=Ref('bld.stellarator'),
        opening_radius=STELLARATOR_OPENING_RADIUS, opening_height=STELLARATOR_OPENING_HEIGHT)
    age = AGES.index(STELLARATOR_SURVEY_AGE)
    tech('tech.stellarator_survey', 'Stellarator Survey', age, 'spaceport', 300 + age * 50,
         {'wealth': 100 * (age + 1), 'knowledge': 50 * (age + 1)})
    row('tech_effect', tech_id=Ref('tech.stellarator_survey'), effect='enable_rule',
        rule_key='stellarator_survey')


def inhibitor_fields(row, tech, need):
    """Task 257: the stat of the jump inhibitor's field and the two researches at the inhibitor
    that widen it, each in its own age (the second needs the first), priced as the spaceport's
    route research of that age. Written after every other definition so earlier ids stay."""
    row('stat', key='field_radius', scope='entity',
        note='milli-tiles of the system plane around its planet a jump inhibitor holds (et_inhibitor.field_radius)')
    # The inhibitor researches them (it takes research orders, no rally point: it trains nothing).
    row('et_producer', entity_type_id=Ref('bld.jump_inhibitor'), has_rally=0)
    radius = INHIBITOR_FIELD_RADIUS
    for key, name, age_key, wide, needs in INHIBITOR_FIELD_RESEARCH:
        age = AGES.index(age_key)
        full = 'tech.' + key
        tech(full, name, age, 'jump_inhibitor', 300 + age * 50,
             {'wealth': 100 * (age + 1), 'knowledge': 50 * (age + 1)})
        if needs:
            # Its own group: the age and the earlier research are both needed.
            need(full, 'tech.' + needs, 1)
        row('modifier', source_def_id=Ref(full), target_def_id=Ref('bld.jump_inhibitor'),
            stat_key='field_radius', op='add', value=wide - radius)
        radius = wide


def ascension(row, tech):
    """Task 76: the ascension project at the library, the descent order, the bodies of the
    celestial home and their rule values."""
    import math
    # Researched in the last age (task 164: the Galactic Federation since it was added).
    tech('tech.ascension', 'Ascension', len(AGES) - 1, 'library', ASCENSION_NOMINAL_TICKS, ASCENSION_COST, 'project')
    row('tech_effect', tech_id=Ref('tech.ascension'), effect='ascend')
    row('order_kind', key='descend', needs='', target='point',
        note='an ascended player takes a city on open land of a habitable planet; no executor')
    row('body_kind', key='black_hole', note='the centre of the celestial home (task 76): no surface, no routes')
    row('body_kind', key='celestial', note='the mythical planet of the celestial home where ascended players live: a surface made before play (task 232), no route, no deposits')
    ra, dec = math.radians(GALACTIC_CENTRE_RA_DEG), math.radians(GALACTIC_CENTRE_DEC_DEG)
    direction = (math.cos(dec) * math.cos(ra), math.cos(dec) * math.sin(ra), math.sin(dec))
    for key, value, unit, note in [
        ('ascension.duration_pct', ASCENSION_DURATION_PCT, '%', 'the ascension lasts this share of the research time of the age advance that brought the player its current age'),
        ('ascension.descent_research_pct', DESCENT_RESEARCH_PCT, '%', 'on descent, of each resource the library research costs, this share of the sum of those costs'),
        ('ascension.descent_other_pct', DESCENT_OTHER_PCT, '%', 'on descent, of each other base resource, this share of the sum of all library research costs'),
        ('ascension.descent_citizens', DESCENT_CITIZENS, 'units', 'builders that come with the city on descent'),
        ('ascension.ai_descend_ticks', AI_DESCEND_TICKS, 'ticks', 'an ascended computer player descends this long after it ascended'),
        ('celestial.dir_x', round(direction[0] * 1_000_000), 'millionths', 'unit vector to the galactic centre, equatorial frame (x toward RA 0h)'),
        ('celestial.dir_y', round(direction[1] * 1_000_000), 'millionths', 'y toward RA 6h'),
        ('celestial.dir_z', round(direction[2] * 1_000_000), 'millionths', 'z toward the north celestial pole'),
        ('celestial.distance_pct', CELESTIAL_DISTANCE_PCT, '%', "the celestial home lies this share of the match region's radius from its middle"),
        ('celestial.planet_orbit', CELESTIAL_PLANET_ORBIT, 'system units', 'orbit radius of the mythical planet about the black hole'),
    ]:
        row('game_constant', key=key, value=value, unit=unit, note=note)
    # Task 232 (docs/ascended-play.md, section 1): on ascending the player chooses good or evil and
    # one land unit type as its avatar on Empyrean, which now has a surface; the planet heals it.
    row('order_kind', key='ascend_good', needs='', target='def',
        note='an ascended player chooses the good path and its avatar (subject: a land unit type); no executor')
    row('order_kind', key='ascend_evil', needs='', target='def',
        note='an ascended player chooses the evil path and its avatar (subject: a land unit type); no executor')
    row('game_constant', key='ascended.avatar_heal_pct', value=2, unit='%',
        note='Empyrean heals an avatar by this share of its hit points every game second, in combat too')
    row('game_constant', key='ascended.avatar_grace_ticks', value=6000, unit='ticks',
        note="a new avatar cannot be harmed for this long from the tick it appears (5 game minutes); it ends at once when the avatar attacks an avatar (task 252)")
    row('game_constant', key='ascended.avatar_hp_pct', value=300, unit='%',
        note="an avatar's maximum hit points, as a share of its type's (task 252)")
    # Task 233 (docs/ascended-play.md, section 2): the good terraforms, then creates planet bodies,
    # then stars; its stars win the match. The powers are orders applied at once, with cooldowns.
    row('order_kind', key='create_body', needs='', target='point',
        note="an ascended player of the good creates a planet body on a free orbit (the point of a system's plane): a dormant barren surface; no executor, no cost")
    row('order_kind', key='create_star', needs='', target='none',
        note="an ascended player of the good creates a star system at a point of the star map (the order's text, x,y,z map units) joined by the route rule; no executor, no cost")
    # Task 258 (owner, 2026-12-22, issue #255): on a planet it may paint, the good replaces the
    # whole surface with a new random world from the match's planet generator, as often as it likes.
    row('order_kind', key='regenerate', needs='', target='entity',
        note="an ascended player of the good replaces the surface of a planet it may paint (target: its marker) with a new random world of the match's map style: terrain, heights and deposits; tiles under buildings and units keep their ground; no executor, no cost")
    for key, value, unit, note in [
        ('ascended.good_terraform_n', 5, 'bodies', 'task 233: bodies the good brings to life before it may create planet bodies (every resource body of a map with fewer)'),
        ('ascended.good_create_n', 5, 'bodies', 'task 233: bodies the good created and brought to life before it may create stars'),
        ('ascended.good_star_n', 5, 'systems', 'task 233: star systems the good creates to win the match'),
        ('ascended.create_body_cooldown', 6000, 'ticks', 'task 233: wait after creating a planet body before the next'),
        ('ascended.create_star_cooldown', 12000, 'ticks', 'task 233: wait after creating a star before the next'),
        ('ascended.orbit_clearance', 3000, 'milli-tiles', "task 233: a created body's orbit keeps this far, in tiles of the system's plane, from the star and every other orbit"),
        ('ascended.star_spacing', 60, 'map units', "task 233: a created star stands this far from every system (the catalogue's least spacing, task 161)"),
        ('ascended.star_reach', 12000, 'system units', "task 233: the outermost orbit a created system's plane is laid out for: where its created bodies may circle"),
    ]:
        row('game_constant', key=key, value=value, unit=unit, note=note)
    # Task 234 (docs/ascended-play.md, section 3): the evil destroys cities, then planets, then
    # star systems; its fifth system wins the match. The powers are orders applied at the next
    # tick, with long cooldowns; they never touch the galactic centre or Empyrean.
    row('order_kind', key='destroy_city', needs='', target='entity',
        note="an ascended player of the evil destroys a city of a player it is not allied with: everything in the city's area, buildings to ruins; no executor, no cost")
    row('order_kind', key='destroy_planet', needs='', target='entity',
        note="an ascended player of the evil destroys a planet or resource body (target: its marker): everything on it and in its orbit, claims too; no executor, no cost")
    row('order_kind', key='destroy_star', needs='', target='point',
        note="an ascended player of the evil destroys a star system (target: a point of its plane): every body, ship and route of it; no executor, no cost")
    for key, value, unit, note in [
        ('ascended.evil_city_n', 5, 'cities', 'task 234: cities the evil destroys before it may destroy planets'),
        ('ascended.evil_planet_n', 5, 'bodies', 'task 234: planets or resource bodies the evil destroys before it may destroy star systems'),
        ('ascended.evil_star_n', 5, 'systems', 'task 234: star systems the evil destroys to win the match'),
        ('ascended.destroy_city_cooldown', 12000, 'ticks', 'task 234: wait after destroying a city before the next (10 game minutes)'),
        ('ascended.destroy_planet_cooldown', 36000, 'ticks', 'task 234: wait after destroying a planet before the next (30 game minutes)'),
        ('ascended.destroy_star_cooldown', 72000, 'ticks', 'task 234: wait after destroying a star system before the next (one game hour)'),
    ]:
        row('game_constant', key=key, value=value, unit=unit, note=note)
    # Task 235 (docs/ascended-play.md, section 4): the good places stellarators, neutral rings any
    # player dials a star system's address to open a link to a stellarator there; units sent
    # through come out at the far ring at once.
    # The building itself is defined last (`stellarator`), so earlier ids stay.
    row('order_kind', key='place_stellarator', needs='', target='point',
        note='an ascended player of the good places a stellarator, belonging to no one, on open land of a planet with a surface (facing as a construction); no executor, no cost')
    row('order_kind', key='dial_stellarator', needs='', target='none',
        note='any player dials a star system\'s address (the text: three symbols 0-9A-Z) from an idle stellarator (the executor, belonging to no one): after stellarator.dial_ticks the link opens, that player\'s, to an idle stellarator of that system chosen at random, or nothing answers')
    row('order_kind', key='close_stellarator', needs='', target='none',
        note='the player whose link it is closes it from the dialing stellarator (the executor); applied at once')
    row('order_kind', key='go_through', needs='movement', target='entity', line='move',
        note='a unit walks to a stellarator dialing out and steps through: it comes out at the far ring on free tiles at once; spacecraft cannot')
    for key, value, unit, note in [
        ('ascended.stellarator_cooldown', STELLARATOR_COOLDOWN, 'ticks', 'task 235, 254: wait after placing a stellarator before the next (0: none)'),
        ('stellarator.link_days', STELLARATOR_LINK_DAYS, 'days', 'task 235: a link closes by itself this many revolutions (world.day_ticks) after it opened'),
        ('stellarator.dial_ticks', STELLARATOR_DIAL_TICKS, 'ticks', "task 235: dialing lights the knot's sections one after another this long before the link opens"),
    ]:
        row('game_constant', key=key, value=value, unit=unit, note=note)


# Task 92 (owner, 2026-11-18; docs/unit-series.md section 6): buildings upgraded in place, like
# Farm -> Automated Farm. Old type, new type; the research costs what the new building costs to
# build and takes as long, at the new building's first age.
BUILDING_SUCCESSORS = [('stable', 'vehicle_plant'), ('siege_workshop', 'factory')]
# Refits of the line ships at the dock (the class has no hull after the dreadnought): key, name,
# age, stat, value, operation.
LINE_SHIP_REFITS = [
    ('fire_control', 'Fire Control', 'information', 'range', 2000, 'add'),
    ('armour_belts', 'Armour Belts', 'fusion', 'hp', 25, 'pct'),
]


def unit_series(row, tag, tech, modifier, upgrade, emit):
    """Task 92: the stable becomes the vehicle plant and the siege workshop the factory by a
    research at the old building, and the line ships are refitted at the dock. Defined after
    every other generated definition so the ids of earlier content stay stable."""
    for old, new in BUILDING_SUCCESSORS:
        base = next(b for b in BUILDINGS if b[0] == new)
        _, name, _, age, _, _, timber, _, _ = base
        emit(f"UPDATE entity_type SET upgrades_from_id={val(Ref('bld.' + old))} WHERE id={val(Ref('bld.' + new))};")
        # The helper doubles a unit upgrade's price and time; a building upgrade costs the build.
        upgrade('bld.' + old, 'bld.' + new, name, age, old, (150 + 25 * age) // 2,
                {'timber': timber // 2, 'metal': timber // 4}, 'upgrade')
    row('tag', key='line_ship', category='role')
    for key, series in SHIP_CLASSES.items():
        if series == 'line_ship':
            tag('unit.' + key, 'line_ship')
    for key, name, age_key, stat, value, op in LINE_SHIP_REFITS:
        age = AGES.index(age_key)
        full = 'tech.' + key
        tech(full, name, age, 'dock', 300 + age * 50, {'wealth': 100 * (age + 1), 'knowledge': 50 * (age + 1)})
        modifier(full, stat, value, op, 'line_ship')


# Task 97: the computer players' naval manager reads these weights (docs/computer-player.md,
# "At sea"): key, default, note. Profiles may override them in ai_profile_weight.
NAVAL_WEIGHTS = [
    ('sea.navy_share_pct', 20, 'share of the military target kept at sea while an enemy can be reached by water'),
    ('sea.min_difficulty_rank', 1, 'difficulties of a lower rank stay ashore'),
]


def naval_manager(emit):
    """Task 97: the naval manager's weights, as rows of ai_weight_key (no definitions)."""
    values = ', '.join(f"('{key}',{default},'{note}')" for key, default, note in NAVAL_WEIGHTS)
    emit(f'INSERT INTO ai_weight_key VALUES {values};')


# Task 107 (owner, 2026-11-19): trading at the market, in our own numbers (docs/database.md,
# "Market trading"). A lot is `market.lot_size` units; its price at rest is the resource's
# market_base_price in wealth, before the spread. Wealth is the currency and is not traded;
# knowledge is learned, not bought; rare resources are claimed, not traded.
MARKET_BASE_PRICES = {'food': 100, 'timber': 100, 'metal': 130, 'oil': 160, 'energy': 160}
MARKET_UNTRADED = ['wealth', 'knowledge']
MARKET_CONSTANTS = [
    ('market.lot_size', 100, 'units', 'units of a resource in one lot bought or sold'),
    ('market.price_step_pct', 4, '%', 'each lot bought raises the price by this share of its base price; each lot sold lowers it'),
    ('market.spread_pct.base', 30, '%', 'buying costs half of it above the price, selling pays half of it below; before market_spread modifiers'),
    ('market.spread_pct.min', 2, '%', 'least spread whatever the modifiers'),
    ('market.price_min_pct', 30, '%', 'lowest price, in percent of the base price'),
    ('market.price_max_pct', 300, '%', 'highest price, in percent of the base price'),
    ('market.drift_period_ticks', 20, 'ticks', 'prices drift back toward the base price once in this many ticks'),
    ('market.drift_hundredths', 2, 'hundredths of a lot', 'how far a price drifts back each period: one lot of pressure in 50 periods'),
]
# Research that narrows the spread: track technology, points of spread taken off.
MARKET_SPREAD_TECHS = [('tech.commerce.4', -6), ('tech.commerce.8', -6), ('tech.commerce.12', -6)]
# The computer players' trading (docs/computer-player.md, "At the market"): key, default, note.
MARKET_WEIGHTS = [
    ('market.sell_above', 1500, 'a lot of a resource is sold while more than this is in store'),
    ('market.wealth_reserve', 300, 'wealth kept back when buying'),
    ('market.buy_max_pct', 140, 'no buying above this share of the base price'),
    ('market.sell_min_pct', 70, 'no selling below this share of the base price'),
    ('market.lots_per_thought', 1, 'most lots traded in one thought'),
]


def market_trading(row, modifier, emit):
    """Task 107: the market component, prices, the rule that enables trading, the spread
    research, the buy and sell orders and the computer players' weights (no definitions)."""
    row('et_market', entity_type_id=Ref('bld.market'), currency_id=Ref('res.wealth'))
    for resource, price in MARKET_BASE_PRICES.items():
        emit(f"UPDATE resource SET tradeable=1, market_base_price={price} WHERE id={val(Ref('res.' + resource))};")
    for resource in MARKET_UNTRADED:
        emit(f"UPDATE resource SET tradeable=0 WHERE id={val(Ref('res.' + resource))};")
    emit("UPDATE resource SET tradeable=0 WHERE kind='rare';")
    for key, value, unit, note in MARKET_CONSTANTS:
        row('game_constant', key=key, value=value, unit=unit, note=note)
    row('stat', key='market_spread', scope='player', note='percent between what a lot costs and what it pays at the market')
    for key, value in MARKET_SPREAD_TECHS:
        modifier(key, 'market_spread', value, 'add')
    row('tech_effect', tech_id=Ref('tech.commerce.1'), effect='enable_rule', rule_key='market_trading')
    for kind in ('buy', 'sell'):
        row('order_kind', key=kind, needs='market', target='def',
            note=f"subject = a tradeable resource; one lot {'bought' if kind == 'buy' else 'sold'} at the "
                 "price of the moment, paid in the market's currency; applied at once, the queue stays")
    values = ', '.join(f"('{key}',{default},'{note}')" for key, default, note in MARKET_WEIGHTS)
    emit(f'INSERT INTO ai_weight_key VALUES {values};')


# Task 118 (owner, issue #3, 2026-11-21): alerts when a player's city or army is attacked and
# when foreign ships jump into a system it watches (docs/database.md, "Alerts and jump
# detectors"). Rule values: key, value, unit, note.
ALERT_CONSTANTS = [
    ('alert.attack_repeat_ticks', 600, 'ticks', 'one under-attack alert per city (or area of the field) in this many ticks: a battle is one line'),
    ('alert.marker_ticks', 200, 'ticks', 'an alert marks its place on the minimap and the star map this long; arriving ships stay shown as long'),
]
# The jump detector: a building of the fusion age that watches its whole star system.
DETECTOR_AGE = 'fusion'
DETECTOR_COST = {'metal': 300, 'energy': 150}
# The survey ship's sensor: once researched, a survey ship standing still in a system's plane
# detects arrivals within this distance of it (milli-tiles of the plane; 40 tiles).
SURVEY_SENSOR_RADIUS = 40_000
# Since task 155 with the survey ship, in the starfaring age (key `expansion`).
SURVEY_SENSOR_AGE = 'expansion'


def alerts_and_detectors(definition, row, tag, need, produce, cost, tech):
    """Task 118: the alerts' rule values, the jump detector building (fusion age), the survey
    ship's sensor and the spaceport research that enables it. Defined after every other
    generated definition so the ids of earlier content stay stable."""
    for key, value, unit, note in ALERT_CONSTANTS:
        row('game_constant', key=key, value=value, unit=unit, note=note)
    row('stat', key='detector', scope='entity',
        note='1 when the entity detects jump arrivals (et_detector.enabled is its base)')
    age = AGES.index(DETECTOR_AGE)
    full = 'bld.jump_detector'
    definition('entity_type', full, 'Deep Space Tracking Station')
    # One per city's area (the limit columns have no per-planet scope); several do not
    # duplicate alerts.
    row('entity_type', id=Ref(full), **{'class': 'building'}, ui_group='military', hp=1000, armor=3,
        armor_class_id=Ref('structure', 'armor_class'), los=building_sight(age, 2), footprint_w=2, footprint_h=2,
        build_ticks=150 + 25 * age, ramp_mode='per_type', limit_scope='per_city', limit_count=1,
        first_age_id=Ref('age.' + DETECTOR_AGE))
    tag(full, 'building', 'mechanical')
    need(full, 'age.' + DETECTOR_AGE)
    cost(full, DETECTOR_COST, True)
    for builder in ('citizen', 'worker_drone'):
        produce('unit.' + builder, full, 'construct', 'military')
    # Placed as the jump inhibitor is: in own territory on plain ground.
    row('placement_rule', entity_type_id=Ref(full), rule='in_own_territory')
    row('placement_rule', entity_type_id=Ref(full), rule='on_terrain', ref_def_id=Ref('ter.plain'))
    row('et_detector', entity_type_id=Ref(full), scope='system', radius=0, enabled=1)
    # The survey ship carries the sensor switched off; the research switches it on.
    row('et_detector', entity_type_id=Ref('unit.survey_ship'), scope='radius',
        radius=SURVEY_SENSOR_RADIUS, enabled=0)
    age = AGES.index(SURVEY_SENSOR_AGE)
    full = 'tech.survey_sensor_array'
    tech(full, 'Survey Sensor Array', age, 'spaceport', 300 + age * 50,
         {'wealth': 100 * (age + 1), 'knowledge': 50 * (age + 1)})
    row('modifier', source_def_id=Ref(full), target_def_id=Ref('unit.survey_ship'), stat_key='detector',
        op='set', value=1)


# Task 123: ticks each aircraft takes to take off from the ground into the air, and to land
# (`et_movement.takeoff_ticks`); bigger aircraft take longer. The repair drone hovers and never
# lands (0), nor do the orbital craft, which climb to orbit instead (`climb_ticks`).
TAKEOFF_TICKS = {
    'biplane': 60, 'fighter': 70, 'drone_fighter': 70, 'jet_fighter': 80, 'interceptor': 80,
    'bomber': 90, 'drone_bomber': 90, 'strategic_bomber': 100,
    # Task 119: rotorcraft climb quickly; the crewless one is the quickest.
    'attack_helicopter': 30, 'gunship_helicopter': 36, 'hover_gunship': 24,
}
# Ground an aircraft rolls along its heading while it takes off, and glides over while it lands.
TAKEOFF_RUN = 3000
# Half the larger horizontal extent (span or length) of each aircraft's drawn model, milli-tiles,
# to the nearest hundred (`et_movement.landing_radius`): a parked aircraft keeps this clear of
# buildings and of other aircraft. Measured from the composed models in db/models.
AIRCRAFT_REACH = {
    'biplane': 1400, 'fighter': 1400, 'jet_fighter': 1600, 'drone_fighter': 1200,
    'interceptor': 2100, 'bomber': 2000, 'strategic_bomber': 2200, 'drone_bomber': 1900,
    # Task 119: rotorcraft (the larger of main rotor or boom reach, from the drawn models).
    'attack_helicopter': 1600, 'gunship_helicopter': 2000, 'hover_gunship': 900,
}


# Task 119: the rotorcraft line, oldest first.
ROTORCRAFT = ['attack_helicopter', 'gunship_helicopter', 'hover_gunship']


def aircraft_take_off(row, emit):
    """Task 123: jets and biplanes land and take off. Values only, no new definition, so every
    id stays."""
    row('game_constant', key='air.takeoff_run', value=TAKEOFF_RUN, unit='milli-tiles',
        note='ground an aircraft rolls along its heading while taking off, and glides over while landing')
    for key, ticks in TAKEOFF_TICKS.items():
        emit(f"UPDATE et_movement SET takeoff_ticks={ticks},landing_radius={AIRCRAFT_REACH[key]} "
             f"WHERE entity_type_id={val(Ref('unit.' + key))};")
    # Task 119: rotorcraft climb and descend straight, without a roll.
    for key in ROTORCRAFT:
        emit(f"UPDATE et_movement SET takeoff_run=0 WHERE entity_type_id={val(Ref('unit.' + key))};")


def rotorcraft_hover(row, tag):
    """Task 119: rotorcraft hold a point (tag `hover`: an idle one stays where it is, in the air,
    instead of circling) and the crewless one flies low (tag `low_flight`) and is a drone. Tags
    only, written after every other definition so earlier ids stay."""
    row('tag', key='hover', category='movement')
    row('tag', key='low_flight', category='movement')
    for key in ROTORCRAFT:
        tag('unit.' + key, 'hover')
    tag('unit.hover_gunship', 'low_flight', 'drone')


# Task 120 (owner, issue #3): the drone operator, foot infantry of the information age with a
# cloud of kamikaze drones. One drone kills an infantry unit of its age (assault infantry: 205 hit
# points, plate, armour 2: 210 - 2 = 208) and about ten destroy a main battle tank (328 hit points,
# vehicle 18 %, armour 3: 37 - 3 = 34 a drone, ten drones). Fragmentation is a new damage class:
# deadly to people, weak against armour, hulls, shields and buildings.
DRONE_DAMAGE_CLASS = 'fragmentation'
DRONE_MATRIX = {'vehicle': 18, 'hull': 18, 'structure': 10, 'shield': 10}
# Task 128 (owner, round 17): the drones fly in a square grid (16: four by four) 0.6 tiles apart
# and 1.5 tiles up, over the operator at rest and deployed forward on the target in an attack;
# every drone is one target that a single hit brings down (no drone hit points). Capacity, leash,
# strike range (grid centre to the target's edge), spacing and hover in milli-tiles, ticks per new
# drone, grid speed in milli-tiles per second; the strike (damage, ticks between drones sent) and
# the operator's reach (leash + strike range) are its weapon. A drone leaves every 5 ticks (four a
# second) and dives at 4 tiles a second (`PROJECTILE_SPEED`), so one or two are in the air at once.
# Task 227 (owner, issue #229): the drones reach about a city across, 32 tiles (leash 31 + strike
# range 1; was 7 + 1), and fly at 10 tiles a second (was 5), so the grid is over a target at the
# full reach in about three seconds and a new drone reaches its slot before the next is issued.
DRONE_CLOUD = dict(capacity=16, leash=31000, strike_range=1000, rebuild_ticks=120, drone_speed=10000,
                   spacing=600, hover=1500)
DRONE_STRIKE = (210, 5)


def drone_operator(definition, row, tag, need, produce, cost, weapon):
    """Task 120: the drone operator and its damage class. Written after every other definition so
    earlier ids stay."""
    row('damage_class', key=DRONE_DAMAGE_CLASS)
    for armour, pct in DRONE_MATRIX.items():
        row('damage_matrix', damage_class_id=Ref(DRONE_DAMAGE_CLASS, 'damage_class'),
            armor_class_id=Ref(armour, 'armor_class'), pct=pct)
    full, age = 'unit.drone_operator', AGES.index('information')
    reach = DRONE_CLOUD['leash'] + DRONE_CLOUD['strike_range']
    definition('entity_type', full, 'Drone Operators')
    # The operator is one soldier with a controller: few hit points, light armour. He sees as far
    # as the scout of his age, the farthest any ground unit sees (task 227); beyond that his drones
    # strike what his side sees, as artillery does.
    row('entity_type', id=Ref(full), **{'class': 'unit'}, ui_group='drone_operator', hp=130, armor=2,
        armor_class_id=Ref('flesh', 'armor_class'), los=min(reach + 1000, ground_sight_cap(age) * 1000),
        pop_cost=2, build_ticks=400,
        ramp_mode='per_type', first_age_id=Ref('age.' + AGES[age]))
    tag(full, 'biological', 'military', 'infantry', 'passenger')
    row('et_movement', entity_type_id=Ref(full), movement_class_id=Ref('foot', 'movement_class'), speed=1200)
    damage, ticks = DRONE_STRIKE
    weapon(full, damage, DRONE_DAMAGE_CLASS, reach, ['ground'], ticks)
    row('et_drone_cloud', entity_type_id=Ref(full), **DRONE_CLOUD)
    need(full, 'age.' + AGES[age])
    produce('bld.barracks', full, 'train', 'units')
    cost(full, {'food': 100, 'metal': 80, 'oil': 40}, True)


# Task 130 (owner, 2026-11-23; docs/database.md "Capitals revealed by research"): the space probe,
# an orbital scout of the information age, and the research that reveals the planet's buildings and
# the other players' capitals step by step. The probe is bound to its planet's orbit like the
# satellite, sees less and flies far faster: patrolled round the planet, it sweeps a band of it.
PROBE = dict(hp=80, sight=40, speed=8000, build_ticks=200, prices={'metal': 80, 'oil': 40},
             view=(220, 25))
# key, name, age, producer, the rule it enables (`tech_effect.rule_key`), further prerequisites.
REVEAL_RESEARCH = [
    # Every building on the player's own planet, kept current (units stay in the fog); needs a
    # satellite owned when the research starts.
    ('orbital_survey', 'Orbital Survey', 'information', 'spaceport', 'planet_survey', ['unit.satellite']),
    # The planet of each capital whose system is known.
    ('deep_space_survey', 'Deep Space Survey', 'starfaring', 'spaceport', 'capital_planet', ['tech.orbital_survey']),
    # The city of each capital whose planet is known.
    ('long_range_imaging', 'Long-range Imaging', 'expansion', 'spaceport', 'capital_city', ['tech.deep_space_survey']),
    # Every capital, met or not: research at the Deep Space Tracking Station (the jump detector).
    ('total_network', 'Total Network', 'galactic', 'jump_detector', 'all_capitals', []),
]
# The library's Unification also reveals the capital system of every player met.
UNIFICATION_RULE = 'capital_system'


def capital_reveal(definition, row, tag, need, produce, cost, tech):
    """Task 130: the space probe and the research that reveals planets' buildings and capitals.
    Written after every other definition so earlier ids stay."""
    full, age = 'unit.space_probe', AGES.index('information')
    definition('entity_type', full, 'Space Probes')
    row('entity_type', id=Ref(full), **{'class': 'unit'}, ui_group='space_probe', hp=PROBE['hp'], armor=0,
        armor_class_id=Ref('shield', 'armor_class'), los=PROBE['sight'] * 1000, pop_cost=1,
        build_ticks=PROBE['build_ticks'], ramp_mode='per_type', first_age_id=Ref('age.' + AGES[age]))
    tag(full, 'mechanical', 'orbit_bound')
    row('et_movement', entity_type_id=Ref(full), movement_class_id=Ref('starship', 'movement_class'),
        speed=PROBE['speed'])
    need(full, 'age.' + AGES[age])
    produce('bld.spaceport', full, 'train', 'units')
    cost(full, PROBE['prices'], True)
    planet, system = PROBE['view']
    row('et_view_scale', entity_type_id=Ref(full), planet_pct=planet, system_pct=system)
    row('tech_effect', tech_id=Ref('tech.unification'), effect='enable_rule', rule_key=UNIFICATION_RULE)
    # The Deep Space Tracking Station researches Total Network.
    row('et_producer', entity_type_id=Ref('bld.jump_detector'))
    for key, name, age_key, producer, rule, needs in REVEAL_RESEARCH:
        age = AGES.index(age_key)
        full = 'tech.' + key
        tech(full, name, age, producer, 300 + age * 50,
             {'wealth': 100 * (age + 1), 'knowledge': 50 * (age + 1)})
        for requirement in needs:
            need(full, requirement, 1)
        row('tech_effect', tech_id=Ref(full), effect='enable_rule', rule_key=rule)



# Task 134 (owner, 2026-11-23: "satelites can attack"): the satellite fights for the orbit over
# its planet. Its weapon reaches only the `orbit` layer (enemy satellites, space probes and
# whatever else orbits the planet), as far as a little short of its sight, so a watcher at the
# edge of what it sees is not yet in reach. Light kinetic slugs, instant (`railgun`): a probe
# (80 hit points, no armour) falls to the fourth, a satellite (150) to the eighth; a starship's
# armour stops most of each (a corvette takes 17 a second, the ground battery deals it 258).
SATELLITE_WEAPON = dict(damage=20, damage_class='kinetic', reach=80, reload=20)


def armed_satellites(weapon):
    """Task 134: the satellite's weapon at the `orbit` layer. Written after every other
    definition so earlier weapon ids stay."""
    w = SATELLITE_WEAPON
    weapon('unit.satellite', w['damage'], w['damage_class'], w['reach'] * 1000, ['orbit'], w['reload'])


# Task 146 (owner, 2026-11-23): "we should have energy collecting building before the fusion age
# (lets make a nuclear reactor that will become a fusion reactor in the age before fusion)". The
# reactor is built from the automation age (the freedom age since task 214), without workers,
# and the advance to the fusion age turns every reactor of its owner into the fusion plant (an
# `upgrade_type` effect of the age technology, `docs/database.md`). Its price, time and output lie between the oil well's (120
# timber and 60 metal, 275 ticks, 30 oil a period with three workers) and the fusion plant's (200
# and 100, 375 ticks, 40 energy); one per city, on the fusion plant's footprint, so the plant
# it becomes stands where it stood.
# Task 214 (owner, issue #217: "the nuclear reactor is skipped", it lived for one age at most; the
# owner, 2026-12-06: from the Freedom age): it comes in the freedom age (key `information`) behind
# that age's science research (Computing, the library's freedom row), with the hit points, build
# time, price and output of a building of that age; the advance to the fusion age still turns it
# into the fusion plant, which stays the better site (40 energy).
REACTOR = dict(age='information', track='science.8', hp=2550, size=4, build_ticks=325,
               prices={'timber': 155, 'metal': 75}, energy=32, becomes='bld.fusion_plant',
               becomes_at='fusion')


def nuclear_reactor(definition, row, tag, need, produce, cost, emit):
    """Task 146: the nuclear reactor and its change into the fusion plant. Written after every
    other definition so earlier ids stay."""
    r = REACTOR
    full, age, size = 'bld.nuclear_reactor', AGES.index(r['age']), r['size']
    definition('entity_type', full, 'Nuclear Reactor')
    row('entity_type', id=Ref(full), **{'class': 'building'}, ui_group='economic', hp=r['hp'], armor=3,
        armor_class_id=Ref('structure', 'armor_class'), los=building_sight(age, size), footprint_w=size,
        footprint_h=size, build_ticks=r['build_ticks'], ramp_mode='per_type', limit_scope='per_city',
        limit_count=1, first_age_id=Ref('age.' + AGES[age]))
    tag(full, 'building', 'mechanical', 'gather')
    need(full, 'age.' + AGES[age])
    need(full, 'tech.' + r['track'], 1)
    cost(full, r['prices'], True)
    for builder in ('citizen', 'worker_drone'):
        produce('unit.' + builder, full, 'construct', 'economic')
    for rule in ('in_city_radius', 'in_own_territory'):
        row('placement_rule', entity_type_id=Ref(full), rule=rule)
    row('placement_rule', entity_type_id=Ref(full), rule='on_terrain', ref_def_id=Ref('ter.plain'))
    row('et_gather_site', entity_type_id=Ref(full), resource_id=Ref('res.energy'), slots_base=0, slots_max=0,
        slots_per_node=0, node_radius=0, needs_node_terrain_id=None, self_income=r['energy'])
    # The fusion plant is the next step of the reactor's line; the advance to the fusion age
    # changes the reactors already standing (and those being built) into it.
    emit(f"UPDATE entity_type SET upgrades_from_id={val(Ref(full))} WHERE id={val(Ref(r['becomes']))};")
    row('tech_effect', tech_id=Ref('tech.age.' + r['becomes_at']), effect='upgrade_type',
        from_def_id=Ref(full), target_def_id=Ref(r['becomes']))


# Task 214 (owner, issue #217: "in the last ages energy gathering reaches thousands, even ten
# thousand, while food stays capped around 600; more upgrades are welcome"). Food comes only
# from farms of one worker each, at most five a city, and its last research was the industrial
# age's (+45 % in all), while the late ages cost far more food than anything else (the library's
# advances and tracks, the soldiers). The granary gets a ladder of later researches (key, name,
# age, `income.food` percent), each after the one before it, priced as the granary's others ...
FOOD_RESEARCH = [('mechanised_farming', 'Mechanised Farming', 'modern', 20),
                 ('hydroponics', 'Hydroponics', 'automation', 25),
                 ('vertical_farming', 'Vertical Farming', 'fusion', 30),
                 ('food_synthesis', 'Food Synthesis', 'starfaring', 40)]
# ... and the advance into each of these ages multiplies the food income (and the commerce cap
# with it, or the food would stop at the cap) by this percent, on top of every resource's step.
FOOD_STEP_PCT = {'modern': 110, 'information': 110, 'automation': 115, 'fusion': 115, 'starfaring': 120}


def late_food(tech, need, modifier):
    """Task 214: the granary's late researches and the food steps of the late age advances.
    Written after every other definition so earlier ids stay."""
    previous = 'tech.' + next(r for b, _, r in RESEARCH if b == 'granary').split('|')[-1].split(':')[0]
    for key, name, age, amount in FOOD_RESEARCH:
        full, ordinal = 'tech.' + key, AGES.index(age)
        tech(full, name, ordinal, 'granary', 300 + ordinal * 50,
             {'wealth': 100 * (ordinal + 1), 'knowledge': 50 * (ordinal + 1)})
        need(full, previous, 1)
        modifier(full, 'income.food', amount)
        previous = full
    for age, pct in FOOD_STEP_PCT.items():
        modifier('tech.age.' + age, 'income.food', pct, 'mul')
        modifier('tech.age.' + age, 'commerce_cap', pct, 'mul')


# Task 215 (owner, 2026-12-06, after issue #217: energy from the Freedom age has no use "unless we
# allow a spaceport (space centre?) that builds satellites and space probes"): a space centre of the
# Freedom age (key `information`), behind that age's science research (Computing, as the reactor),
# one per player. It costs metal and wealth, pays an energy upkeep while it works, and launches
# four kinds of orbiter, each paid mostly in energy (the age's main use of it) and metal at the
# Freedom age's unit factor (PRICE_PCT). Docs: docs/database.md "The space centre (task 215)".
SPACE_CENTRE = dict(key='space_centre', name='Space Centre', age='information', track='science.8',
                    hp=2600, size=6, build_ticks=400, prices={'metal': 400, 'wealth': 300},
                    upkeep=('energy', 10, 600), view=(240, 25))
# key, name, hit points, sight (tiles), speed, build ticks, prices (before the age's factor),
# life (ticks; 0 lasts), inclination (millidegrees; None holds over a point), bonus cap,
# explores its star system, most a player may have (0: no limit), modifier rows as
# (stat, op, value, target definition or None) counted once for each one up, up to the cap.
ORBITERS = [
    # Circles the planet on an inclined great circle for five minutes and lifts the fog under it:
    # 6 tiles a second round a median planet (768 tiles) is a lap in about two minutes, the band
    # 48 tiles wide.
    ('observation_satellite', 'Observation Satellites', 60, 24, 6000, 240, {'metal': 60, 'energy': 50},
     6000, 50_000, 0, 0, 0, []),
    # Research 3 % faster and wealth income 3 % higher for each, at most three.
    ('communication_satellite', 'Communication Satellites', 100, 8, 1500, 300, {'metal': 80, 'energy': 70},
     0, None, 3, 0, 0, [('research_time', 'pct', -3, None), ('income.wealth', 'pct', 3, None)]),
    # What is on the planet below moves 3 % faster and aims 5 % better for each, at most two.
    ('navigation_satellite', 'Navigation Satellites', 100, 8, 1500, 300, {'metal': 80, 'energy': 70},
     0, None, 2, 0, 0, [('speed', 'pct', 3, None), ('accuracy', 'pct', 5, None)]),
    # Flies round the home star system, so its bodies and what they hold are known when the system
    # view opens (Fusion age), and the Advance to Spacefaring researches 15 % faster while it is up.
    # One per player.
    ('deep_space_probe', 'Deep Space Probes', 60, 30, 6000, 400, {'metal': 100, 'energy': 100},
     0, None, 1, 1, 1, [('research_time', 'pct', -15, 'tech.age.starfaring')]),
]


def space_centre(definition, row, tag, need, produce, cost):
    """Task 215: the space centre, its satellites and its probe. Written after every other
    definition so earlier ids stay."""
    c = SPACE_CENTRE
    full, age, size = 'bld.' + c['key'], AGES.index(c['age']), c['size']
    row('stat', key='accuracy', scope='entity', note='percent chance a weapon hits (et_weapon.accuracy_pct is its base; task 215)')
    definition('entity_type', full, c['name'])
    for key, name, *_ in ORBITERS:
        definition('entity_type', 'unit.' + key, name)
    row('entity_type', id=Ref(full), **{'class': 'building'}, ui_group='military', hp=c['hp'], armor=3,
        armor_class_id=Ref('structure', 'armor_class'), los=building_sight(age, size), footprint_w=size,
        footprint_h=size, build_ticks=c['build_ticks'], ramp_mode='per_type', limit_scope='per_player',
        limit_count=1, first_age_id=Ref('age.' + AGES[age]))
    tag(full, 'building', 'mechanical', 'production')
    need(full, 'age.' + AGES[age])
    need(full, 'tech.' + c['track'], 1)
    cost(full, c['prices'])
    for builder in ('citizen', 'worker_drone'):
        produce('unit.' + builder, full, 'construct', 'military')
    for rule in ('in_own_territory',):
        row('placement_rule', entity_type_id=Ref(full), rule=rule)
    row('placement_rule', entity_type_id=Ref(full), rule='on_terrain', ref_def_id=Ref('ter.plain'))
    resource, upkeep, period = c['upkeep']
    row('et_producer', entity_type_id=Ref(full), upkeep_resource_id=Ref('res.' + resource), upkeep=upkeep,
        upkeep_period_ticks=period)
    planet, system = c['view']
    for key, name, hp, sight, speed, ticks, prices, life, inclination, cap, explores, limit, mods in ORBITERS:
        unit = 'unit.' + key
        row('entity_type', id=Ref(unit), **{'class': 'unit'}, ui_group=key, hp=hp, armor=0,
            armor_class_id=Ref('shield', 'armor_class'), los=sight * 1000, pop_cost=1, build_ticks=ticks,
            ramp_mode='per_type', limit_scope='per_player' if limit else 'none', limit_count=limit,
            first_age_id=Ref('age.' + AGES[age]))
        # Bound to its planet's orbit, as the satellite of the spaceport, unless it explores.
        tag(unit, 'mechanical', *(() if explores else ('orbit_bound',)))
        row('et_movement', entity_type_id=Ref(unit), movement_class_id=Ref('starship', 'movement_class'), speed=speed)
        row('et_orbiter', entity_type_id=Ref(unit), life_ticks=life, inclination_mdeg=inclination,
            bonus_cap=cap, explores_system=explores)
        need(unit, 'age.' + AGES[age])
        produce(full, unit, 'train', 'units')
        cost(unit, prices, True)
        row('et_view_scale', entity_type_id=Ref(unit), planet_pct=planet, system_pct=system)
        for stat, op, value, target in mods:
            row('modifier', source_def_id=Ref(unit), target_def_id=Ref(target) if target else None,
                stat_key=stat, op=op, value=value)


# Task 221 (owner, issue #223, 2026-12-06: "When the capital city is conquered, then the next city
# that is still owned by the player becomes the capital. The player can also change capital
# mid-game."). Losing the capital costs its player this share of its income of every base resource
# and this much longer research for CAPITAL_LOSS_TICKS (modifier rows with a duration on the
# ability `abl.capital_lost`, tagged `capital_loss`), so taking a capital still matters under the
# conquest rule.
CAPITAL_LOSS_INCOME_PCT = -20
CAPITAL_LOSS_RESEARCH_TIME_PCT = 25  # research 20 % slower
CAPITAL_LOSS_TICKS = 5 * 60 * 20  # five game minutes
# Moving the capital (the order `move_capital` on an own city): this wealth and knowledge at the
# Ancient age, times the age's task 209 factor (PRICE_PCT, as `capital_move_price` modifier rows on
# the ages); the old capital stays for CAPITAL_MOVE_TICKS, and the next move waits
# CAPITAL_MOVE_COOLDOWN_TICKS after this one.
CAPITAL_MOVE_PRICE = {'wealth': 300, 'knowledge': 150}
CAPITAL_MOVE_TICKS = 3 * 60 * 20  # three game minutes
CAPITAL_MOVE_COOLDOWN_TICKS = 20 * 60 * 20  # twenty game minutes


def capital_succession(definition, row, tag):
    """Task 221: the penalty for losing a capital, the price, wait and cooldown of moving it, and
    the order. Written after every other definition so earlier ids stay."""
    row('tag', key='capital_loss', category='rule')
    definition('ability', 'abl.capital_lost', 'Capital lost')
    row('ability', id=Ref('abl.capital_lost'), target='none', effect='apply_modifiers')
    tag('abl.capital_lost', 'capital_loss')
    for resource in BASE_RESOURCES:
        row('modifier', source_def_id=Ref('abl.capital_lost'), stat_key='income.' + resource, op='pct',
            value=CAPITAL_LOSS_INCOME_PCT, duration_ticks=CAPITAL_LOSS_TICKS)
    row('modifier', source_def_id=Ref('abl.capital_lost'), stat_key='research_time', op='pct',
        value=CAPITAL_LOSS_RESEARCH_TIME_PCT, duration_ticks=CAPITAL_LOSS_TICKS)
    row('stat', key='capital_move_price', scope='player',
        note='percent of the base price of moving the capital (capital.move_*; task 221)')
    for ordinal, pct in enumerate(PRICE_PCT):
        if pct != 100:
            row('modifier', source_def_id=Ref('age.' + AGES[ordinal]), stat_key='capital_move_price', op='pct',
                value=pct - 100)
    for resource, amount in CAPITAL_MOVE_PRICE.items():
        row('game_constant', key='capital.move_' + resource, value=amount, unit=resource,
            note='task 221: moving the capital costs this at the Ancient age, times the stat capital_move_price')
    row('game_constant', key='capital.move_ticks', value=CAPITAL_MOVE_TICKS, unit='ticks',
        note='task 221: the old capital stays this long after the order to move it')
    row('game_constant', key='capital.move_cooldown_ticks', value=CAPITAL_MOVE_COOLDOWN_TICKS, unit='ticks',
        note='task 221: after a move the next one waits this long')
    row('order_kind', key='move_capital', needs='', target='none',
        note='task 221: an own complete city becomes the capital after capital.move_ticks; paid at once; no executor queue')


# Task 141 (owner, 2026-11-23): citizens are called up as militia and stood down again, free
# and at once inside their own territory. The militia is a line of its own with a step for every
# step of the line infantry, in that step's age: the same weapon (damage class, reach, reload,
# projectile) at MILITIA_PCT of its damage, MILITIA_PCT of its hit points, no armour and no plate,
# the citizen's pace and population. It gathers and builds nothing. The advance to a step's age
# changes the militia standing into that step, as the reactor becomes the fusion plant.
MILITIA_PCT = 60
# Display names of the steps by the age they begin in; a step keeps the latest name at or before
# its age.
MILITIA_NAMES = {0: 'Levies', 3: 'Militia', 5: 'Home Guard', 8: 'Civil Defence', 10: 'Planetary Guard'}
# The workers that are called up (`et_call_up`): the steps of the civilian line.
MILITIA_WORKERS = ('citizen', 'worker_drone')


def militia_steps():
    """The militia steps (key, name, age, hit points, damage, reach, damage class), one per
    step of the line infantry and derived from it."""
    steps = []
    infantry = next(s for line, _, s in LINES if line == 'infantry')
    for step in infantry.split('|'):
        key, _, age, *_ = step.split(':')
        age = int(age)
        scale = lambda n: n * (100 + 15 * age) // 100  # noqa: E731 - the infantry's own scale
        reach = 0 if age <= 2 else 5000
        dc = 'energy' if age >= 10 else 'bullet' if age >= 3 else 'melee'
        name = MILITIA_NAMES[max(a for a in MILITIA_NAMES if a <= age)]
        steps.append(('unit.militia_' + AGES[age], name, age, scale(100) * MILITIA_PCT // 100,
                      scale(9) * MILITIA_PCT // 100, reach, dc, 'unit.' + key))
    return steps


def militia(definition, row, tag, need, weapon):
    """Task 141: the militia line and the link from each worker to it. Written after every other
    definition so earlier ids stay."""
    steps = militia_steps()
    for key, name, *_ in steps:
        definition('entity_type', key, name)
    previous = None
    for key, name, age, hp, damage, reach, dc, infantry in steps:
        row('entity_type', id=Ref(key), **{'class': 'unit'}, ui_group='militia', hp=hp, armor=0,
            armor_class_id=Ref('flesh', 'armor_class'), los=unit_sight('infantry', infantry, age, reach),
            pop_cost=1, build_ticks=0, ramp_mode='none', upgrades_from_id=Ref(previous) if previous else None,
            first_age_id=Ref('age.' + AGES[age]))
        tag(key, 'biological', 'military', 'infantry', 'passenger')
        row('et_movement', entity_type_id=Ref(key), movement_class_id=Ref('foot', 'movement_class'), speed=1300)
        if reach:
            PROJECTILES[key] = PROJECTILES[infantry]
        weapon(key, damage, dc, reach, ['ground'], 30)
        need(key, 'age.' + AGES[age])
        if previous:
            row('tech_effect', tech_id=Ref('tech.age.' + AGES[age]), effect='upgrade_type',
                from_def_id=Ref(previous), target_def_id=Ref(key))
        previous = key
    for worker in MILITIA_WORKERS:
        row('et_call_up', entity_type_id=Ref('unit.' + worker), militia_type_id=Ref(steps[0][0]))


# Task 147 (owner, 2026-11-23): fortifications from palisades through walls (classical to
# enlightenment) to defensive lines (industrial to fusion), dragged as lines of one-tile
# segments with gates, and minefields from the industrial age. Each kind is one type whose
# look follows its owner's age; the advance into a kind's first age changes the segments and
# gates of the kind before into it (as the reactor becomes the fusion plant), and the later ages
# of a kind add hit points, armour and build time through modifiers of their advances.
# segment key, name, gate key, gate name, first age, last age, hit points, more a later age,
# armour, prices of a segment, build ticks
FORTIFICATIONS = [
    ('palisade', 'Palisade', 'palisade_gate', 'Palisade Gate', 'ancient', 'ancient', 500, 0, 2,
     {'timber': 10}, 60),
    ('stone_wall', 'Stone Wall', 'wall_gate', 'Wall Gate', 'classical', 'enlightenment', 1500, 300, 4,
     {'timber': 12, 'metal': 6}, 100),
    ('defensive_line', 'Defensive Line', 'checkpoint', 'Checkpoint', 'industrial', 'fusion', 2600, 300, 8,
     {'timber': 8, 'metal': 14}, 90),
]
FORTIFICATION_TRACK = 'military.1'      # the palisade's research, as the barracks'
FORTIFICATION_SIGHT = 3000              # a sentry on the wall
FORTIFICATION_TICKS_PER_AGE = 10        # build ticks a later age of a kind adds
GATE_HP_PCT, GATE_PRICE_PCT, GATE_TICKS_PCT = 150, 300, 200
GATE_WIDTH = 3  # tiles along the line, one deep (owner, 2026-11-25: "3 times wide")
# The minefield: one mine per tile, hidden from enemies, spent on the first enemy ground unit
# over it. Its damage grows by MINE_DAMAGE_PER_AGE with every age after its first.
MINEFIELD = dict(key='minefield', name='Minefield', age='industrial', hp=100, damage=140,
                 damage_class='explosive', build_ticks=40, prices={'timber': 5, 'metal': 15})
MINE_DAMAGE_PER_AGE = 12
MINE_LAST_AGE = 'fusion'
# What sees a mine: units tagged MINE_DETECTOR_TAG once their owner has researched the mine
# detectors at the barracks, within MINE_DETECTION_RADIUS of it.
MINE_DETECTORS = dict(key='tech.mine_detectors', name='Mine Detectors', age='industrial',
                      building='barracks', ticks=400, prices={'food': 100, 'metal': 150})
MINE_DETECTOR_TAG = 'infantry'
MINE_DETECTION_RADIUS = 4000


def fortifications(definition, row, tag, need, produce, cost, modifier):
    """Task 147: palisades, walls, defensive lines, their gates, the minefield and the research
    that detects mines. Written after every other definition so earlier ids stay."""
    row('tag', key='fortification', category='structure')
    row('stat', key='mine_detection', scope='entity',
        note='1 when the entity sees enemy mines within mine.detection_radius (task 147)')
    row('game_constant', key='mine.detection_radius', value=MINE_DETECTION_RADIUS, unit='milli-tiles',
        note='how far a unit with the stat mine_detection sees enemy mines (task 147)')
    kinds = [(seg, gate) for seg, _, gate, *_ in FORTIFICATIONS]
    for seg, name, gate, gate_name, *_ in FORTIFICATIONS:
        definition('entity_type', 'bld.' + seg, name)
        definition('entity_type', 'bld.' + gate, gate_name)
    definition('entity_type', 'bld.' + MINEFIELD['key'], MINEFIELD['name'])

    def building(full, hp, armour, ticks, first, sight, previous, width=1):
        row('entity_type', id=Ref(full), **{'class': 'building'}, ui_group='fortification', hp=hp, armor=armour,
            armor_class_id=Ref('structure', 'armor_class'), los=sight, footprint_w=width, footprint_h=1,
            build_ticks=ticks, ramp_mode='none', limit_scope='none', limit_count=0,
            upgrades_from_id=Ref(previous) if previous else None, first_age_id=Ref('age.' + AGES[first]))
        need(full, 'age.' + AGES[first])
        for builder in ('citizen', 'worker_drone'):
            produce('unit.' + builder, full, 'construct', 'fortification')
        row('placement_rule', entity_type_id=Ref(full), rule='in_own_territory')
        row('placement_rule', entity_type_id=Ref(full), rule='on_terrain', ref_def_id=Ref('ter.plain'))

    previous = (None, None)
    for (seg, _, gate, _, first, last, hp, more, armour, prices, ticks), (old_seg, old_gate) in \
            zip(FORTIFICATIONS, [previous] + kinds[:-1]):
        first, last = AGES.index(first), AGES.index(last)
        for full, pct, price_pct, ticks_pct, old in (('bld.' + seg, 100, 100, 100, old_seg),
                                                     ('bld.' + gate, GATE_HP_PCT, GATE_PRICE_PCT, GATE_TICKS_PCT, old_gate)):
            # A gate is GATE_WIDTH tiles along its line, one deep (task 147b).
            building(full, hp * pct // 100, armour, ticks * ticks_pct // 100, first, FORTIFICATION_SIGHT,
                     'bld.' + old if old else None, GATE_WIDTH if full == 'bld.' + gate else 1)
            tag(full, 'building', 'mechanical', 'fortification')
            cost(full, {r: n * price_pct // 100 for r, n in prices.items()})
            if first == 0:
                need(full, 'tech.' + FORTIFICATION_TRACK, 1)
            if old:
                # The advance into this kind's first age changes the standing ones into it.
                row('tech_effect', tech_id=Ref('tech.age.' + AGES[first]), effect='upgrade_type',
                    from_def_id=Ref('bld.' + old), target_def_id=Ref(full))
            for age in range(first + 1, last + 1):
                advance = 'tech.age.' + AGES[age]
                row('modifier', source_def_id=Ref(advance), target_def_id=Ref(full), stat_key='hp', op='add',
                    value=more * pct // 100)
                row('modifier', source_def_id=Ref(advance), target_def_id=Ref(full), stat_key='armor', op='add', value=1)
                row('modifier', source_def_id=Ref(advance), target_def_id=Ref(full), stat_key='build_time', op='add',
                    value=FORTIFICATION_TICKS_PER_AGE * ticks_pct // 100)
        row('et_fortification', entity_type_id=Ref('bld.' + gate), gate=1)
        row('et_fortification', entity_type_id=Ref('bld.' + seg), gate=0, gate_type_id=Ref('bld.' + gate))
    m = MINEFIELD
    full, first, last = 'bld.' + m['key'], AGES.index(m['age']), AGES.index(MINE_LAST_AGE)
    building(full, m['hp'], 0, m['build_ticks'], first, 0, None)
    tag(full, 'building', 'mechanical')
    cost(full, m['prices'])
    row('et_minefield', entity_type_id=Ref(full), damage=m['damage'],
        damage_class_id=Ref(m['damage_class'], 'damage_class'))
    for age in range(first + 1, last + 1):
        row('modifier', source_def_id=Ref('tech.age.' + AGES[age]), target_def_id=Ref(full), stat_key='attack',
            op='add', value=MINE_DAMAGE_PER_AGE)
    d = MINE_DETECTORS
    definition('tech', d['key'], d['name'])
    row('tech', id=Ref(d['key']), kind='upgrade', track='', level=0, research_ticks=d['ticks'])
    need(d['key'], 'age.' + d['age'])
    cost(d['key'], d['prices'])
    modifier(d['key'], 'mine_detection', 1, 'add', MINE_DETECTOR_TAG)


# Task 157 (owner, 2026-11-25): "cities and forts (their upgrades in their line) should have their
# own shield gained through research, in the freedom age they can research missile shield, the
# upgrade to laser shield and energy shield", and "make the shields expensive to research". Each
# research costs at least as much as the advance into its age (Freedom 1 750 food and knowledge,
# 1 800 ticks; Automation 2 000 and 2 000 ticks; Fusion 2 250 and 2 200 ticks) in metal and knowledge (and energy for
# the Energy Shield), and takes longer. Key, name, age, price, research ticks, the research before
# it, the interception it adds by damage class (percent; the stats `intercept.<class>` add up over
# the researches), the pool it adds (percent of the building's hit points).
SHIELDS = [
    ('tech.missile_shield', 'Missile Shield', 'information', {'metal': 2000, 'knowledge': 2000}, 2000, None,
     {'explosive': 35}, 0),
    ('tech.laser_shield', 'Laser Shield', 'automation', {'metal': 2500, 'knowledge': 2500}, 2400,
     'tech.missile_shield', {'explosive': 20, 'bullet': 35, 'kinetic': 30}, 0),
    ('tech.energy_shield', 'Energy Shield', 'fusion', {'metal': 3000, 'knowledge': 3000, 'energy': 800}, 2800,
     'tech.laser_shield', {}, 50),
]
# Who holds a shield: every type of the city line and the fort line, found by their tags, and what
# it covers beyond its footprint (milli-tiles): a city covers its city area (its economic radius,
# which the simulation adds), a fort four tiles around it.
SHIELD_COVER = {'city': 0, 'fort': 4000}
# Where the researches are made: the city, every player's first building.
SHIELD_RESEARCH_AT = 'city'
# The pool recharges RECHARGE_PCT of itself every RECHARGE_PERIOD ticks once RECHARGE_DELAY ticks
# passed without a hit (empty to full in 20 s), paying RECHARGE_COST energy per 100 points.
SHIELD_RECHARGE = dict(delay=200, period=20, pct=5, resource='energy', cost=10)
INTERCEPTED_CLASSES = ('explosive', 'bullet', 'kinetic')


def shields(definition, row, tag, need, cost, modifier, emit):
    """Task 157: the three shield researches, their stats and the shield component of the city and
    fort lines. Written after every other definition so earlier ids stay."""
    for dc in INTERCEPTED_CLASSES:
        row('stat', key='intercept.' + dc, scope='entity',
            note=f'percent of the {dc} projectiles thrown at what a shield covers that it shoots down (task 157)')
    row('stat', key='shield_pool', scope='entity',
        note="percent of a shield building's hit points its pool holds (task 157)")
    r = SHIELD_RECHARGE
    for target, cover in SHIELD_COVER.items():
        emit('INSERT INTO et_shield(entity_type_id,cover,recharge_delay_ticks,recharge_period_ticks,recharge_pct,'
             f"recharge_resource_id,recharge_cost) SELECT def_id,{cover},{r['delay']},{r['period']},{r['pct']},"
             f"{val(Ref('res.' + r['resource']))},{r['cost']} FROM def_tag WHERE tag_id={val(Ref(target, 'tag'))} "
             'ORDER BY def_id;')
    for key, name, age, prices, ticks, before, intercepts, pool in SHIELDS:
        definition('tech', key, name)
        row('tech', id=Ref(key), kind='upgrade', track='', level=0, research_ticks=ticks)
        need(key, 'age.' + age)
        if before:
            need(key, before, 1)
        cost(key, prices)
        for target in SHIELD_COVER:
            for dc, pct in intercepts.items():
                modifier(key, 'intercept.' + dc, pct, 'add', target)
            if pool:
                modifier(key, 'shield_pool', pool, 'add', target)


# Task 156 (owner, 2026-11-25): "it would be interesting if later after the fusion age we get a
# shield emitter." The fortification line after the defensive line, from the Spacefaring age to
# the last: emitters laid along a dragged line like walls, an energy field between neighbouring
# emitters that blocks every walker, and a shield gate (3 tiles wide) that lets the owner's team
# through. Each emitter pays an energy upkeep every period; unpaid, its field drops and only the
# emitters block. The advance into the Spacefaring age changes the defensive lines and
# checkpoints standing into emitters and shield gates, keeping their line and facing.
# segment key, name, gate key, gate name, first age, last age, hit points, more a later age,
# armour, prices of an emitter, build ticks, the kind before (segment, gate)
SHIELD_EMITTERS = ('shield_emitter', 'Shield Emitter', 'shield_gate', 'Shield Gate', 'starfaring', 'federation',
                   3800, 300, 12, {'metal': 45}, 120, ('defensive_line', 'checkpoint'))
# Tiles of field between two emitters: a straight line has an emitter every FIELD_GAP + 1 tiles.
FIELD_GAP = 2
# Energy an emitter pays every FIELD_UPKEEP_PERIOD ticks (an income period); a gate pays
# GATE_PRICE_PCT of it, as it costs.
FIELD_UPKEEP = 2
FIELD_UPKEEP_PERIOD = 600


def shield_emitters(definition, row, tag, need, produce, cost):
    """Task 156: the shield emitter, the shield gate and their field. Written after every other
    definition so earlier ids stay."""
    seg, name, gate, gate_name, first, last, hp, more, armour, prices, ticks, (old_seg, old_gate) = SHIELD_EMITTERS
    first, last = AGES.index(first), AGES.index(last)
    definition('entity_type', 'bld.' + seg, name)
    definition('entity_type', 'bld.' + gate, gate_name)
    for full, pct, price_pct, ticks_pct, old, width in (
            ('bld.' + seg, 100, 100, 100, old_seg, 1),
            ('bld.' + gate, GATE_HP_PCT, GATE_PRICE_PCT, GATE_TICKS_PCT, old_gate, GATE_WIDTH)):
        row('entity_type', id=Ref(full), **{'class': 'building'}, ui_group='fortification', hp=hp * pct // 100,
            armor=armour, armor_class_id=Ref('structure', 'armor_class'), los=FORTIFICATION_SIGHT, footprint_w=width,
            footprint_h=1, build_ticks=ticks * ticks_pct // 100, ramp_mode='none', limit_scope='none', limit_count=0,
            upgrades_from_id=Ref('bld.' + old), first_age_id=Ref('age.' + AGES[first]))
        need(full, 'age.' + AGES[first])
        for builder in ('citizen', 'worker_drone'):
            produce('unit.' + builder, full, 'construct', 'fortification')
        row('placement_rule', entity_type_id=Ref(full), rule='in_own_territory')
        row('placement_rule', entity_type_id=Ref(full), rule='on_terrain', ref_def_id=Ref('ter.plain'))
        tag(full, 'building', 'mechanical', 'fortification')
        cost(full, {r: n * price_pct // 100 for r, n in prices.items()})
        # The advance into the first age changes the standing ones of the kind before.
        row('tech_effect', tech_id=Ref('tech.age.' + AGES[first]), effect='upgrade_type',
            from_def_id=Ref('bld.' + old), target_def_id=Ref(full))
        for age in range(first + 1, last + 1):
            advance = 'tech.age.' + AGES[age]
            row('modifier', source_def_id=Ref(advance), target_def_id=Ref(full), stat_key='hp', op='add',
                value=more * pct // 100)
            row('modifier', source_def_id=Ref(advance), target_def_id=Ref(full), stat_key='armor', op='add', value=1)
            row('modifier', source_def_id=Ref(advance), target_def_id=Ref(full), stat_key='build_time', op='add',
                value=FORTIFICATION_TICKS_PER_AGE * ticks_pct // 100)
        row('et_field_emitter', entity_type_id=Ref(full), gap=FIELD_GAP, upkeep_period_ticks=FIELD_UPKEEP_PERIOD,
            upkeep_resource_id=Ref('res.energy'), upkeep=FIELD_UPKEEP * price_pct // 100)
    row('et_fortification', entity_type_id=Ref('bld.' + gate), gate=1)
    row('et_fortification', entity_type_id=Ref('bld.' + seg), gate=0, gate_type_id=Ref('bld.' + gate))


# Task 167 (owner, 2026-11-25: "a dock transport ship that can take personnel (units) onboard";
# age 2 accepted 2026-11-26): one class of sea transports trained at the dock, each look replacing
# the one before it by an upgrade. Unarmed; the warships of its age answer it. It carries land
# units (tag `sea_passenger`: every unit that walks or drives) up to its capacity in population.
# key, name, age, base hit points (before the age scale), speed, capacity, price (before the scale).
SEA_TRANSPORTS = [
    ('cog', 'Cogs', 'medieval', 300, 1500, 10, {'timber': 80, 'metal': 20}),
    ('fluyt', 'Fluyts', 'gunpowder', 340, 1700, 15, {'timber': 90, 'metal': 30}),
    ('troopship', 'Troopships', 'industrial', 400, 2000, 20, {'timber': 40, 'metal': 80, 'oil': 10}),
    ('landing_ship', 'Landing Ships', 'modern', 460, 2200, 25, {'metal': 110, 'oil': 30}),
]
SEA_PASSENGER_TAG = 'sea_passenger'
# The movement classes of the units a sea transport carries: on foot, wheeled and tracked.
SEA_PASSENGER_CLASSES = ('foot', 'wheeled')


def sea_transports(definition, row, tag, need, produce, cost, upgrade, emit):
    """Task 167: the sea transports and the tag of the units they carry. Written after every other
    definition so earlier ids stay. Returns the keys of the upgrade research, which the caller puts
    at the dock after every earlier button."""
    row('tag', key=SEA_PASSENGER_TAG, category='role')
    classes = ','.join(val(c) for c in SEA_PASSENGER_CLASSES)
    emit(f"INSERT INTO def_tag(def_id,tag_id) SELECT et.id,{val(Ref(SEA_PASSENGER_TAG, 'tag'))} FROM entity_type et "
         f"JOIN et_movement m ON m.entity_type_id=et.id JOIN movement_class c ON c.id=m.movement_class_id "
         f"WHERE et.class='unit' AND c.key IN ({classes}) ORDER BY et.id;")
    researches, old = [], None
    for key, name, age_key, hp, speed, capacity, prices in SEA_TRANSPORTS:
        full, age = 'unit.' + key, AGES.index(age_key)
        definition('entity_type', full, name)
    for key, name, age_key, hp, speed, capacity, prices in SEA_TRANSPORTS:
        full, age = 'unit.' + key, AGES.index(age_key)
        scale = lambda n: n * (100 + 15 * age) // 100
        prices = {r: scale(n) for r, n in prices.items()}
        ticks = min(500, 150 + 25 * age)
        row('entity_type', id=Ref(full), **{'class': 'unit'}, ui_group='sea_transport', hp=scale(hp), armor=age // 2,
            armor_class_id=Ref('hull', 'armor_class'), los=(8 + age // 3) * 1000, pop_cost=1, build_ticks=ticks,
            ramp_mode='per_type', upgrades_from_id=Ref(old) if old else None, first_age_id=Ref('age.' + age_key))
        tag(full, 'mechanical', 'military', 'ship')
        row('et_movement', entity_type_id=Ref(full), movement_class_id=Ref('ship', 'movement_class'), speed=speed)
        row('et_container', entity_type_id=Ref(full), capacity=capacity, accept_tag_id=Ref(SEA_PASSENGER_TAG, 'tag'))
        need(full, 'age.' + age_key)
        produce('bld.dock', full, 'train', 'units')
        cost(full, prices, True)
        if old:
            upgrade(old, full, name, age, 'dock', ticks, prices)
            researches.append('tech.up.' + key)
        old = full
    return researches


# Automated sites whose key and name are not "auto_<site>" / "Automated <Site>"
# (owner 2026-11-17: the automated university is the Auto Lab).
AUTO_SITE_NAMES = {'university': ('auto_lab', 'Auto Lab')}


def auto_key(site):
    """Definition key of the automated version of a gather site."""
    return 'bld.' + AUTO_SITE_NAMES.get(site, ('auto_' + site,))[0]


def auto_name(site):
    """Display name of the automated version of a gather site."""
    return AUTO_SITE_NAMES.get(site, (None, 'Automated ' + site.replace('_', ' ').title()))[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true', help='fail if the checked-in seed is stale')
    args = parser.parse_args()
    original = SEED.read_text()
    if BEGIN not in original:
        original = original.replace('COMMIT;', BEGIN + '\n' + END + '\n\nCOMMIT;')
    before, rest = original.split(BEGIN, 1)
    _, after = rest.split(END, 1)
    expected = before + generate() + after
    if not expected.startswith(NOTICE):
        expected = NOTICE + expected
    if args.check:
        if SEED.read_text() != expected:
            parser.exit(1, 'seed.sql differs: run python3 db/content/generate.py\n')
    else:
        SEED.write_text(expected)
        print(curation_summary())
        print(cluster_summary())


if __name__ == '__main__':
    main()
