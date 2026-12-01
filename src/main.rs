use std::collections::HashMap;

use bevy::prelude::*;
use bevy::app::{PluginGroup, Update};
use bevy::ecs::component::Component;
use bevy::ecs::entity::Entity;
use bevy::ecs::query::{With, Without};
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::system::Query;
use bevy::image::{ImageArrayLayout, ImageLoaderSettings, ImagePlugin};
use bevy::input::ButtonInput;
use bevy::input::keyboard::KeyCode;
use bevy::math::{IVec2, NormedVectorSpace, Vec2, Vec3};
use bevy::sprite_render::{TileData, TilemapChunk, TilemapChunkTileData};
use bevy::{DefaultPlugins, app::{App, Startup}, asset::{AssetServer, Assets}, camera::Camera2d, ecs::system::{Commands, Res, ResMut},image::{TextureAtlas, TextureAtlasLayout}, math::UVec2, sprite::Sprite, utils::default};

use rand::{Rng, SeedableRng};
use rand::rngs::StdRng;

const OFFSETS: [IVec2; 81] = [
    IVec2::new(-4, -4), IVec2::new(-3, -4), IVec2::new(-2, -4), IVec2::new(-1, -4), IVec2::new(0, -4), IVec2::new(1, -4), IVec2::new(2, -4), IVec2::new(3, -4), IVec2::new(4, -4),
    IVec2::new(-4, -3), IVec2::new(-3, -3), IVec2::new(-2, -3), IVec2::new(-1, -3), IVec2::new(0, -3), IVec2::new(1, -3), IVec2::new(2, -3), IVec2::new(3, -3), IVec2::new(4, -3),
    IVec2::new(-4, -2), IVec2::new(-3, -2), IVec2::new(-2, -2), IVec2::new(-1, -2), IVec2::new(0, -2), IVec2::new(1, -2), IVec2::new(2, -2), IVec2::new(3, -2), IVec2::new(4, -2),
    IVec2::new(-4, -1), IVec2::new(-3, -1), IVec2::new(-2, -1), IVec2::new(-1, -1), IVec2::new(0, -1), IVec2::new(1, -1), IVec2::new(2, -1), IVec2::new(3, -1), IVec2::new(4, -1),
    IVec2::new(-4, 0), IVec2::new(-3, 0), IVec2::new(-2, 0), IVec2::new(-1, 0), IVec2::new(0, 0), IVec2::new(1, 0), IVec2::new(2, 0), IVec2::new(3, 0), IVec2::new(4, 0),
    IVec2::new(-4, 1), IVec2::new(-3, 1), IVec2::new(-2, 1), IVec2::new(-1, 1), IVec2::new(0, 1), IVec2::new(1, 1), IVec2::new(2, 1), IVec2::new(3, 1), IVec2::new(4, 1),
    IVec2::new(-4, 2), IVec2::new(-3, 2), IVec2::new(-2, 2), IVec2::new(-1, 2), IVec2::new(0, 2), IVec2::new(1, 2), IVec2::new(2, 2), IVec2::new(3, 2), IVec2::new(4, 2),
    IVec2::new(-4, 3), IVec2::new(-3, 3), IVec2::new(-2, 3), IVec2::new(-1, 3), IVec2::new(0, 3), IVec2::new(1, 3), IVec2::new(2, 3), IVec2::new(3, 3), IVec2::new(4, 3),
    IVec2::new(-4, 4), IVec2::new(-3, 4), IVec2::new(-2, 4), IVec2::new(-1, 4), IVec2::new(0, 4), IVec2::new(1, 4), IVec2::new(2, 4), IVec2::new(3, 4), IVec2::new(4, 4),
];

const PLAYER_SPEED: f32 = 10.0;
const PLAYER_MAX_HEALTH: f32 = 100.0;
const BLOCKS_PER_CHUNK: UVec2 = UVec2::splat(8);
const BLOCK_SIZE: UVec2 = UVec2::splat(32);
const CHUNK_WHOLE_SIZE: UVec2 = UVec2::splat(8 * 32);

fn main() {
    println!("Hello, world!");

    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(ImagePlugin::default_nearest()))
        .add_systems(Startup, (setup, setup_hp_bar))    
        .add_systems(Update, (movement, enemy_damage))
        .add_systems(Update, (camera_movement, enemy_movement).after(movement))
        .add_systems(Update, (chunk_management).after(movement))
        .add_systems(Update, update_hp_bar);
    
    app.insert_resource(GameState {
        loaded: HashMap::new(),
        player_pos: Vec2::new(0.0, 0.0),
        player_health: PLAYER_MAX_HEALTH,
        tileset: None,
    }); 
    app.insert_resource(GameRng(StdRng::from_os_rng()));
    app.run();
}

#[derive(Component)]
struct Player {}

#[derive(Component)]
struct Enemy {
    speed: f32, 
    damage: f32,
    shooter: bool, 
}

#[derive(Component)]
struct Projectile {
    lifetime: u16,
    damage: f32,
}

fn camera_movement(
    player: Query<&Transform, (With<Player>, Without<Camera2d>)>,
    mut camera: Query<&mut Transform, With<Camera2d>>,
) {
    let Ok(player_transform) = player.single() else {return};
    let Ok(mut camera_transform) = camera.single_mut() else {return};

    let distance = player_transform.translation - camera_transform.translation;
    let to_move = distance * 0.5;

    if distance.length() > 0.01 {
        camera_transform.translation += to_move;
    } else {
        camera_transform.translation = player_transform.translation;
    }
}

fn chunk_management(
    mut game_state: ResMut<GameState>,
    mut commands: Commands,
    mut rng: ResMut<GameRng>
) {
    let player_chunk = game_state.player_pos.floor().as_ivec2();
    
    let stale: Vec<IVec2> = game_state
        .loaded
        .keys()
        .filter(|chunk| (**chunk - player_chunk).abs().max_element() > 4)
        .copied()
        .collect();

    for chunk in stale {
        if let Some((_, entity)) = game_state.loaded.remove(&chunk) {
            commands.entity(entity).despawn();
        }
    }

    for offset in OFFSETS {
        let absolute = player_chunk + offset;
        if !game_state.loaded.contains_key(&absolute) {
            load_chunk(absolute, &mut commands, &mut game_state, &mut rng); 
        }
    }
}

 fn movement(
    mut game_state: ResMut<GameState>,
    mut player: Query<&mut Transform, With<Player>>,
    keys: Res<ButtonInput<KeyCode>>,
) {
    let Ok(mut player_transform) = player.single_mut() else {return};

    let mut input = Vec2::new(0.0, 0.0);

    if keys.pressed(KeyCode::KeyW) { 
        input.y += 1.0;
    }
    if keys.pressed(KeyCode::KeyA) { 
        input.x -= 1.0;
    }
    if keys.pressed(KeyCode::KeyD) { 
        input.x += 1.0;
    }
    if keys.pressed(KeyCode::KeyS) { 
        input.y -= 1.0;
    }

    input = input.normalize_or_zero();

    input.x *= PLAYER_SPEED;
    input.y *= PLAYER_SPEED;

    player_transform.translation += input.extend(0.0);
    game_state.player_pos += input / CHUNK_WHOLE_SIZE.as_vec2();

}

fn enemy_movement(
    mut game_state: ResMut<GameState>,
    mut enemies: Query<(&Enemy, &mut Transform)>, 
) {
    for (enemy, mut transform) in enemies {
        let dir = 
            (game_state.player_pos * CHUNK_WHOLE_SIZE.as_vec2() 
            - transform.translation.truncate()).normalize_or_zero();

        transform.translation += (enemy.speed * dir).extend(0.0);

    }
}

fn load_chunk(offset: IVec2, commands: &mut Commands, game_state: &mut GameState, rng: &mut GameRng) {
    let tiles: Vec<Option<TileData>> = (0..64u16)
        .map(|i| Some(TileData::from_tileset_index(rng.0.random_range(0..7))))
        .collect();
    let pos = offset.as_vec2() * CHUNK_WHOLE_SIZE.as_vec2();
    let entity = commands.spawn((
        TilemapChunk {
            chunk_size: BLOCKS_PER_CHUNK,
            tile_display_size: BLOCK_SIZE,
            tileset: game_state.tileset.clone().unwrap(),   
            ..default()
        },
        TilemapChunkTileData(tiles.clone()),
        Transform::from_translation(pos.extend(0.0)),
    )).id();

    game_state.loaded.insert(offset, (true, entity));
 }


#[derive(Resource)]
struct GameState {
    loaded: HashMap<IVec2, (bool, Entity)>,
    player_pos: Vec2,
    player_health: f32,
    tileset: Option<Handle<Image>>,
}

#[derive(Resource)]
struct GameRng(StdRng);

fn setup( 
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut texture_atlas_layouts: ResMut<Assets<TextureAtlasLayout>>, 
    mut game_state: ResMut<GameState>,
    mut rng: ResMut<GameRng>
) {

    commands.spawn(Camera2d);

    let texture = asset_server.load("textures/atlas.png");
    let layout = TextureAtlasLayout::from_grid(UVec2::splat(32), 2, 2, None, None);
    let texture_atlas_layout = texture_atlas_layouts.add(layout);

    commands.spawn((
        Sprite {
            image: texture.clone(),
            texture_atlas: Some(TextureAtlas {
                layout: texture_atlas_layout.clone(),
                index: 0,
            }),
            ..default()
        },
        Transform::from_scale(Vec3::splat(1.5)),
        Player{},
    ));


    let tileset: Handle<Image> = asset_server
        .load_builder()
        .with_settings(|settings: &mut ImageLoaderSettings| {
            settings.array_layout = Some(ImageArrayLayout::RowCount { rows: 7 });
        })
        .load("textures/tileset.png");

    game_state.tileset = Some(tileset);

    for offset in OFFSETS {
        load_chunk(offset, &mut commands, &mut game_state, &mut rng);
    }
    game_state.player_pos = Vec2::splat(0.0);

    commands.spawn((
        Sprite {
            image: texture.clone(),
            texture_atlas: Some(TextureAtlas { layout: texture_atlas_layout.clone(), index: 1 }),
            ..default()
        },
        Transform::from_scale(Vec3::splat(1.5)).with_translation(Vec3::new(0.0, -5.0, 0.0) * BLOCK_SIZE.extend(0).as_vec3()),
        Enemy {
            speed: 2.0,
            damage: 10.0,
            shooter: false
        }
    ));
}

#[derive(Component)]
struct PlayerHpBar;

fn setup_hp_bar(
    mut commands: Commands
) {
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(20.0),
            top: Val::Px(20.0),
            width: Val::Px(200.0),
            height: Val::Px(20.0),
            ..default()
        },
        BackgroundColor(Color::srgb(0.9, 0.4, 0.3)),
    ));

    commands.spawn((
        PlayerHpBar,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(20.0),
            top: Val::Px(20.0),
            width: Val::Px(200.0),
            height: Val::Px(20.0),
            ..default()
        },
        BackgroundColor(Color::srgb(0.1, 0.8, 0.2)),
    ));
}

fn update_hp_bar(
    mut game_state: ResMut<GameState>,
    mut bar: Query<&mut Node, With<PlayerHpBar>>,
) {
    let ratio = (game_state.player_health / PLAYER_MAX_HEALTH);
    let Ok(mut node) = bar.single_mut() else {return}; 
    node.width = Val::Px(200.0 * ratio);
}

fn enemy_damage(
    mut game_state: ResMut<GameState>,
    enemies: Query<(&Enemy, &mut Transform)>, 
) {
    for (enemy, transform) in enemies {
        let distance = 
            (game_state.player_pos * CHUNK_WHOLE_SIZE.as_vec2() 
            - transform.translation.truncate()).length();

        if distance <= (2 * BLOCK_SIZE.x) as f32 {
            game_state.player_health -= enemy.damage;
        }


    }
}

