use std::path::PathBuf;

use shade_core::datatypes::{CFrame, Color3, UDim2, Vector3};
use shade_core::instance::game::get_service;
use shade_core::instance::{Instance, Variant};
use shade_core::layout::desired_script_path;
use shade_core::project::Project;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    Blank,
    TwoD,
    FirstPerson,
    ThirdPerson,
}

impl Template {
    pub const ALL: [Template; 4] = [Template::Blank, Template::TwoD, Template::FirstPerson, Template::ThirdPerson];

    pub fn title(self) -> &'static str {
        match self {
            Template::Blank => "Blank",
            Template::TwoD => "2D",
            Template::FirstPerson => "3D First Person",
            Template::ThirdPerson => "3D Third Person",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Template::Blank => "An empty scene with a sky and a camera.",
            Template::TwoD => "A side-on platformer drawn with GUI: a player square that runs and jumps across tagged platforms.",
            Template::FirstPerson => "A floor, some crates and a first-person controller: mouse look, WASD, Shift to run, Space to jump.",
            Template::ThirdPerson => "A floor, some crates and a character with an orbiting camera: mouse to orbit, wheel to zoom, WASD, Space to jump.",
        }
    }
}

#[derive(Clone, Debug)]
pub struct NewProject {
    pub name: String,
    pub author: String,
    pub version: String,
    pub icon: Option<PathBuf>,
    pub location: PathBuf,
    pub template: Template,
}

impl NewProject {
    pub fn folder(&self) -> PathBuf {
        self.location.join(shade_core::layout::sanitize(self.name.trim()))
    }
}

const FIRST_PERSON: &str = r#"local RunService = game:GetService("RunService")
local UserInputService = game:GetService("UserInputService")

local WALK_SPEED = 16
local RUN_SPEED = 28
local JUMP_SPEED = 50
local GRAVITY = 196.2
local SENSITIVITY = 0.0035
local EYE_HEIGHT = 1.6

local camera = workspace.CurrentCamera
camera.CameraType = Enum.CameraType.Scriptable
UserInputService.MouseBehavior = Enum.MouseBehavior.LockCenter

local body = workspace:WaitForChild("Player")
body.Transparency = 1
local params = RaycastParams.new()
params.FilterDescendantsInstances = { body }

local position = body.Position
local halfHeight = body.Size.Y / 2
local yaw, pitch = 0, 0
local fallSpeed = 0

UserInputService.InputBegan:BindAction("mouse", function(input)
	if input.KeyCode == Enum.KeyCode.Escape then
		UserInputService.MouseBehavior = Enum.MouseBehavior.Default
	elseif input.UserInputType == Enum.UserInputType.MouseButton1 then
		UserInputService.MouseBehavior = Enum.MouseBehavior.LockCenter
	end
end)

local function held(key)
	return UserInputService:IsKeyDown(key)
end

local function blocked(from, step)
	if step.Magnitude < 1e-4 then
		return false
	end
	return workspace:Raycast(from, step.Unit * (step.Magnitude + 1), params) ~= nil
end

RunService.Heartbeat:BindAction("controller", function(deltaTime)
	if UserInputService.MouseBehavior == Enum.MouseBehavior.LockCenter then
		local delta = UserInputService:GetMouseDelta()
		yaw -= delta.X * SENSITIVITY
		pitch = math.clamp(pitch - delta.Y * SENSITIVITY, -1.45, 1.45)
	end
	local facing = CFrame.Angles(0, yaw, 0)
	local move = Vector3.zero
	if held("W") then move += facing.LookVector end
	if held("S") then move -= facing.LookVector end
	if held("D") then move += facing.RightVector end
	if held("A") then move -= facing.RightVector end
	if move.Magnitude > 0 then
		local speed = if held("LeftShift") then RUN_SPEED else WALK_SPEED
		local step = move.Unit * speed * deltaTime
		if not blocked(position, step) then
			position += step
		end
	end
	local ground = workspace:Raycast(position, Vector3.new(0, -(halfHeight + 0.5), 0), params)
	if ground and fallSpeed <= 0 then
		fallSpeed = 0
		position = Vector3.new(position.X, ground.Position.Y + halfHeight, position.Z)
		if held("Space") then
			fallSpeed = JUMP_SPEED
		end
	else
		fallSpeed -= GRAVITY * deltaTime
	end
	position += Vector3.new(0, fallSpeed * deltaTime, 0)
	if position.Y < -100 then
		position, fallSpeed = Vector3.new(0, 10, 0), 0
	end
	body.CFrame = CFrame.new(position) * facing
	camera.CFrame = CFrame.new(position + Vector3.new(0, EYE_HEIGHT, 0)) * facing * CFrame.Angles(pitch, 0, 0)
end)
"#;

const THIRD_PERSON: &str = r#"local RunService = game:GetService("RunService")
local UserInputService = game:GetService("UserInputService")

local WALK_SPEED = 16
local RUN_SPEED = 28
local JUMP_SPEED = 50
local GRAVITY = 196.2
local SENSITIVITY = 0.0035
local MIN_ZOOM, MAX_ZOOM = 4, 40

local camera = workspace.CurrentCamera
camera.CameraType = Enum.CameraType.Scriptable
UserInputService.MouseBehavior = Enum.MouseBehavior.LockCenter

local character = workspace:WaitForChild("Player")
local params = RaycastParams.new()
params.FilterDescendantsInstances = { character }

local position = character.Position
local halfHeight = character.Size.Y / 2
local yaw, pitch = 0, -0.35
local facingYaw = 0
local zoom = 14
local fallSpeed = 0

UserInputService.InputBegan:BindAction("mouse", function(input)
	if input.KeyCode == Enum.KeyCode.Escape then
		UserInputService.MouseBehavior = Enum.MouseBehavior.Default
	elseif input.UserInputType == Enum.UserInputType.MouseButton1 then
		UserInputService.MouseBehavior = Enum.MouseBehavior.LockCenter
	end
end)

UserInputService.InputChanged:BindAction("zoom", function(input)
	if input.UserInputType == Enum.UserInputType.MouseWheel then
		zoom = math.clamp(zoom - input.Position.Z * 2, MIN_ZOOM, MAX_ZOOM)
	end
end)

local function held(key)
	return UserInputService:IsKeyDown(key)
end

local function blocked(from, step)
	if step.Magnitude < 1e-4 then
		return false
	end
	return workspace:Raycast(from, step.Unit * (step.Magnitude + 1), params) ~= nil
end

RunService.Heartbeat:BindAction("controller", function(deltaTime)
	if UserInputService.MouseBehavior == Enum.MouseBehavior.LockCenter then
		local delta = UserInputService:GetMouseDelta()
		yaw -= delta.X * SENSITIVITY
		pitch = math.clamp(pitch - delta.Y * SENSITIVITY, -1.2, 0.6)
	end
	local view = CFrame.Angles(0, yaw, 0)
	local move = Vector3.zero
	if held("W") then move += view.LookVector end
	if held("S") then move -= view.LookVector end
	if held("D") then move += view.RightVector end
	if held("A") then move -= view.RightVector end
	if move.Magnitude > 0 then
		move = move.Unit
		facingYaw = math.atan2(-move.X, -move.Z)
		local speed = if held("LeftShift") then RUN_SPEED else WALK_SPEED
		local step = move * speed * deltaTime
		if not blocked(position, step) then
			position += step
		end
	end
	local ground = workspace:Raycast(position, Vector3.new(0, -(halfHeight + 0.5), 0), params)
	if ground and fallSpeed <= 0 then
		fallSpeed = 0
		position = Vector3.new(position.X, ground.Position.Y + halfHeight, position.Z)
		if held("Space") then
			fallSpeed = JUMP_SPEED
		end
	else
		fallSpeed -= GRAVITY * deltaTime
	end
	position += Vector3.new(0, fallSpeed * deltaTime, 0)
	if position.Y < -100 then
		position, fallSpeed = Vector3.new(0, 10, 0), 0
	end
	character.CFrame = CFrame.new(position) * CFrame.Angles(0, facingYaw, 0)
	local focus = position + Vector3.new(0, halfHeight + 0.5, 0)
	local orbit = CFrame.Angles(0, yaw, 0) * CFrame.Angles(pitch, 0, 0)
	local offset = -orbit.LookVector * zoom
	local hit = workspace:Raycast(focus, offset, params)
	local eye = if hit then hit.Position - offset.Unit * 0.5 else focus + offset
	camera.CFrame = CFrame.lookAt(eye, focus)
end)
"#;

const TWO_D: &str = r#"local RunService = game:GetService("RunService")
local UserInputService = game:GetService("UserInputService")
local CollectionService = game:GetService("CollectionService")

local SPEED = 320
local JUMP_SPEED = 620
local GRAVITY = 1600

local GameUI = game:GetService("GameUI")
local STAGE = Vector2.new(1280, 720)

local screen = GameUI:WaitForChild("Game")
local stage = screen:WaitForChild("World")
local fit = stage:WaitForChild("Fit")
local player = stage:WaitForChild("Player")
local start = Vector2.new(player.Position.X.Offset, player.Position.Y.Offset)
local size = Vector2.new(player.Size.X.Offset, player.Size.Y.Offset)
local position = start
local velocity = Vector2.zero
local grounded = false

local function solids()
	local boxes = {}
	for _, frame in CollectionService:GetTagged("Solid") do
		table.insert(boxes, {
			x = frame.Position.X.Offset,
			y = frame.Position.Y.Offset,
			w = frame.Size.X.Offset,
			h = frame.Size.Y.Offset,
		})
	end
	return boxes
end

local function overlaps(x, y, box)
	return x < box.x + box.w and x + size.X > box.x and y < box.y + box.h and y + size.Y > box.y
end

local function held(...)
	for _, key in { ... } do
		if UserInputService:IsKeyDown(key) then
			return true
		end
	end
	return false
end

RunService.Heartbeat:BindAction("platformer", function(deltaTime)
	local viewport = GameUI:GetViewportSize()
	fit.Scale = math.min(viewport.X / STAGE.X, viewport.Y / STAGE.Y)
	deltaTime = math.min(deltaTime, 1 / 30)
	local direction = 0
	if held("A", "Left") then direction -= 1 end
	if held("D", "Right") then direction += 1 end
	velocity = Vector2.new(direction * SPEED, velocity.Y + GRAVITY * deltaTime)
	if grounded and held("Space", "W", "Up") then
		velocity = Vector2.new(velocity.X, -JUMP_SPEED)
	end
	local boxes = solids()
	local x = position.X + velocity.X * deltaTime
	for _, box in boxes do
		if overlaps(x, position.Y, box) then
			x = if velocity.X > 0 then box.x - size.X else box.x + box.w
		end
	end
	local y = position.Y + velocity.Y * deltaTime
	grounded = false
	for _, box in boxes do
		if overlaps(x, y, box) then
			if velocity.Y > 0 then
				y = box.y - size.Y
				grounded = true
			else
				y = box.y + box.h
			end
			velocity = Vector2.new(velocity.X, 0)
		end
	end
	position = Vector2.new(math.clamp(x, 0, STAGE.X - size.X), y)
	if position.Y > STAGE.Y + 200 then
		position, velocity = start, Vector2.zero
	end
	player.Position = UDim2.fromOffset(position.X, position.Y)
end)
"#;

fn set(instance: &Instance, property: &str, value: Variant) -> Result<(), String> {
    instance.set_property(property, value).map_err(|error| format!("{}.{property}: {error}", instance.class_name()))
}

fn make(class: &str, name: &str, parent: &Instance) -> Result<Instance, String> {
    let instance = Instance::new(class).map_err(|error| error.to_string())?;
    instance.set_name(name).map_err(|error| error.to_string())?;
    instance.set_parent(Some(parent)).map_err(|error| error.to_string())?;
    Ok(instance)
}

fn part(parent: &Instance, name: &str, size: Vector3, position: Vector3, color: Color3) -> Result<Instance, String> {
    let part = make("Part", name, parent)?;
    set(&part, "Size", Variant::Vector3(size))?;
    set(&part, "CFrame", Variant::CFrame(CFrame::new(position)))?;
    set(&part, "Color", Variant::Color3(color))?;
    set(&part, "Anchored", Variant::Bool(true))?;
    Ok(part)
}

fn frame(parent: &Instance, name: &str, position: UDim2, size: UDim2, color: Color3) -> Result<Instance, String> {
    let frame = make("Frame", name, parent)?;
    set(&frame, "Position", Variant::UDim2(position))?;
    set(&frame, "Size", Variant::UDim2(size))?;
    set(&frame, "BackgroundColor3", Variant::Color3(color))?;
    let _ = set(&frame, "BorderSizePixel", Variant::Number(0.0));
    Ok(frame)
}

fn script(project: &Project, parent: &Instance, name: &str, source: &str) -> Result<(), String> {
    let script = make("Script", name, parent)?;
    let path = desired_script_path(&script, project.start_scene()).ok_or("could not place the script")?;
    set(&script, "SourcePath", Variant::String(path.clone()))?;
    let absolute = project.resolve(&path);
    if let Some(directory) = absolute.parent() {
        std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    }
    std::fs::write(&absolute, source).map_err(|error| format!("could not write {path}: {error}"))
}

fn world(project: &Project, game: &Instance, third_person: bool) -> Result<(), String> {
    let workspace = get_service(game, "Workspace").ok_or("the scene has no Workspace")?;
    let gray = Color3::from_rgb(108.0, 112.0, 118.0);
    part(&workspace, "Baseplate", Vector3::new(256.0, 2.0, 256.0), Vector3::new(0.0, -1.0, 0.0), gray)?;
    let crate_color = Color3::from_rgb(168.0, 120.0, 72.0);
    for (index, (x, z, size)) in [(10.0, -14.0, 4.0), (16.0, -12.0, 6.0), (-12.0, -20.0, 5.0), (-18.0, 8.0, 8.0), (24.0, 18.0, 3.0)].into_iter().enumerate() {
        part(&workspace, &format!("Crate{}", index + 1), Vector3::new(size, size, size), Vector3::new(x, size / 2.0, z), crate_color)?;
    }
    let ramp = part(&workspace, "Ramp", Vector3::new(8.0, 4.0, 12.0), Vector3::new(-6.0, 2.0, 18.0), crate_color)?;
    if let Some(wedge) = shade_core::enums::PART_SHAPE.item_by_name("Wedge") {
        set(&ramp, "Shape", Variant::Enum(wedge))?;
    }
    let body_color = if third_person { Color3::from_rgb(214.0, 92.0, 66.0) } else { gray };
    let player = part(&workspace, "Player", Vector3::new(2.0, 5.0, 2.0), Vector3::new(0.0, 4.0, 0.0), body_color)?;
    set(&player, "CanCollide", Variant::Bool(false))?;
    if let Some(camera) = get_service(game, "Workspace").and_then(|workspace| workspace.find_first_child_of_class("Camera")) {
        let _ = set(&camera, "CFrame", Variant::CFrame(CFrame::look_at(Vector3::new(0.0, 12.0, 24.0), Vector3::new(0.0, 2.0, 0.0), Vector3::new(0.0, 1.0, 0.0))));
    }
    let scripts = get_service(game, "GameScriptService").ok_or("the scene has no GameScriptService")?;
    script(project, &scripts, "Controller", if third_person { THIRD_PERSON } else { FIRST_PERSON })
}

fn flat(project: &Project, game: &Instance) -> Result<(), String> {
    let ui = get_service(game, "GameUI").ok_or("the scene has no GameUI")?;
    let screen = make("ScreenGui", "Game", &ui)?;
    frame(&screen, "Backdrop", UDim2::from_scale(0.0, 0.0), UDim2::from_scale(1.0, 1.0), Color3::from_rgb(20.0, 22.0, 26.0))?;
    let world = frame(&screen, "World", UDim2::from_scale(0.5, 0.5), UDim2::from_offset(1280.0, 720.0), Color3::from_rgb(38.0, 42.0, 48.0))?;
    set(&world, "AnchorPoint", Variant::Vector2(shade_core::datatypes::Vector2::new(0.5, 0.5)))?;
    let _ = set(&world, "ClipsDescendants", Variant::Bool(true));
    make("UIScale", "Fit", &world)?;
    let ground = Color3::from_rgb(92.0, 98.0, 104.0);
    for (name, x, y, w, h) in [
        ("Ground", 0.0, 640.0, 1280.0, 80.0),
        ("Ledge", 200.0, 520.0, 200.0, 24.0),
        ("Step", 480.0, 420.0, 160.0, 24.0),
        ("High", 720.0, 320.0, 220.0, 24.0),
        ("Wall", 1040.0, 480.0, 40.0, 160.0),
    ] {
        let solid = frame(&world, name, UDim2::from_offset(x, y), UDim2::from_offset(w, h), ground)?;
        solid.add_tag("Solid").map_err(|error| error.to_string())?;
    }
    frame(&world, "Player", UDim2::from_offset(80.0, 560.0), UDim2::from_offset(36.0, 48.0), Color3::from_rgb(236.0, 196.0, 84.0))?;
    let scripts = get_service(game, "GameScriptService").ok_or("the scene has no GameScriptService")?;
    script(project, &scripts, "Platformer", TWO_D)
}

fn scripted_camera(game: &Instance) -> Result<(), String> {
    let workspace = get_service(game, "Workspace").ok_or("the scene has no Workspace")?;
    let scriptable = shade_core::enums::CAMERA_TYPE.item_by_name("Scriptable").ok_or("missing camera type")?;
    set(&workspace, "DefaultCameraType", Variant::Enum(scriptable))
}

pub fn create(options: &NewProject) -> Result<PathBuf, String> {
    let name = options.name.trim();
    if name.is_empty() {
        return Err(String::from("Give the project a name"));
    }
    let folder = options.folder();
    if folder.join(shade_core::project::PROJECT_FILE).exists() {
        return Err(format!("{} already has a project", folder.display()));
    }
    let mut project = Project::create(&folder, name).map_err(|error| error.to_string())?;
    let mut settings = project.settings().clone();
    settings.author = options.author.trim().to_string();
    if !options.version.trim().is_empty() {
        settings.version = options.version.trim().to_string();
    }
    if let Some(icon) = &options.icon {
        let extension = icon.extension().map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_else(|| String::from("png"));
        let relative = format!("icon.{extension}");
        std::fs::copy(icon, project.assets_dir().join(&relative)).map_err(|error| format!("could not copy the icon: {error}"))?;
        settings.icon = relative;
    }
    project.set_settings(settings).map_err(|error| error.to_string())?;
    if options.template != Template::Blank {
        let scene = project.start_scene().to_string();
        let game = project.load_scene(&scene, None).map_err(|error| error.to_string())?;
        match options.template {
            Template::TwoD => flat(&project, &game)?,
            Template::FirstPerson => world(&project, &game, false)?,
            Template::ThirdPerson => world(&project, &game, true)?,
            Template::Blank => {}
        }
        scripted_camera(&game)?;
        project.write_scene(&scene, &game).map_err(|error| error.to_string())?;
    }
    Ok(folder)
}

pub fn default_location() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .map(|home| home.join("Shade Projects"))
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_create_projects() {
        let keep = std::env::var_os("SHADE_TEMPLATE_OUTPUT").map(PathBuf::from);
        let location = keep.clone().unwrap_or_else(|| std::env::temp_dir().join(format!("shade-templates-{}", std::process::id())));
        for template in Template::ALL {
            let options = NewProject {
                name: format!("My {}", template.title()),
                author: String::from("Tester"),
                version: String::from("1.2.3"),
                icon: None,
                location: location.clone(),
                template,
            };
            let folder = create(&options).unwrap();
            let project = Project::open(&folder).unwrap();
            assert_eq!(project.settings().author, "Tester");
            assert_eq!(project.settings().version, "1.2.3");
            let game = project.load_scene(project.start_scene(), None).unwrap();
            let scripts: Vec<Instance> = game.descendants().into_iter().filter(|instance| instance.class_name() == "Script").collect();
            match template {
                Template::Blank => {
                    assert!(scripts.is_empty());
                    assert!(!project.scripts_dir().exists());
                }
                _ => {
                    assert_eq!(scripts.len(), 1);
                    let path = shade_core::ssmf::script_path(&scripts[0]).unwrap();
                    assert!(project.resolve(&path).exists(), "{path}");
                }
            }
        }
        if keep.is_none() {
            let _ = std::fs::remove_dir_all(&location);
        }
    }
}
