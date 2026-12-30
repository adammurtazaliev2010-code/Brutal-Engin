//! All egui panels of the editor.

use crate::{project, Cmd, Editor, Mode, Tab};
use brutal_engine::glam::Vec2;
use brutal_engine::scene::*;
use egui::{Color32, Key, Modifiers, Sense};

pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("fira".into(), std::sync::Arc::new(egui::FontData::from_static(crate::FONT)));
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts.families.entry(family).or_default().insert(0, "fira".into());
    }
    ctx.set_fonts(fonts);
    ctx.set_visuals(egui::Visuals::dark());
}

fn to_color(c: [f32; 4]) -> Color32 {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(b(c[0]), b(c[1]), b(c[2]), b(c[3]))
}

fn color_edit(ui: &mut egui::Ui, c: &mut [f32; 4]) {
    let mut col = to_color(*c);
    if ui.color_edit_button_srgba(&mut col).changed() {
        let u = col.to_srgba_unmultiplied();
        *c = [u[0] as f32 / 255.0, u[1] as f32 / 255.0, u[2] as f32 / 255.0, u[3] as f32 / 255.0];
    }
}

fn lang_label(langs: &[brutal_engine::extscript::Language], ext: &str) -> String {
    if ext == "rhai" {
        return "Rhai".into();
    }
    langs.iter().find(|l| l.ext == ext).map(|l| l.name.clone()).unwrap_or_else(|| ext.to_owned())
}

fn drag(ui: &mut egui::Ui, v: &mut f32, speed: f32) {
    ui.add(egui::DragValue::new(v).speed(speed));
}

fn row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.label(label);
        add(ui);
    });
}

impl Editor {
    pub fn ui(&mut self, ctx: &egui::Context) {
        let playing = self.mode == Mode::Play;

        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S)) {
            self.cmds.push(Cmd::Save);
        }
        if !playing && !ctx.wants_keyboard_input() {
            if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)) || ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Y)) {
                self.cmds.push(Cmd::Redo);
            } else if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z)) {
                self.cmds.push(Cmd::Undo);
            }
        }
        // F5 starts the game, Shift+F5 stops it
        if ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::F5)) {
            if playing {
                self.cmds.push(Cmd::Stop);
            }
        } else if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5)) && !playing {
            self.cmds.push(Cmd::Play);
        }
        for f in ctx.input(|i| i.raw.dropped_files.clone()) {
            if let Some(p) = f.path {
                self.cmds.push(Cmd::Import(p));
            }
        }

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button("Файл", |ui| {
                    if ui.button("Проекты...").clicked() {
                        self.show_projects = true;
                        ui.close_menu();
                    }
                    if ui.button("Сохранить   Ctrl+S").clicked() {
                        self.cmds.push(Cmd::Save);
                        ui.close_menu();
                    }
                    if ui.button("Экспорт игры").clicked() {
                        self.cmds.push(Cmd::Export);
                        ui.close_menu();
                    }
                    if ui.add_enabled(self.job.is_none(), egui::Button::new("Экспорт под Android (.apk)")).clicked() {
                        self.cmds.push(Cmd::AndroidExport);
                        ui.close_menu();
                    }
                    ui.menu_button("Rust-проект (вся игра на Rust)", |ui| {
                        if ui.button("Создать").clicked() {
                            self.cmds.push(Cmd::RustNew);
                            ui.close_menu();
                        }
                        if ui.add_enabled(self.job.is_none(), egui::Button::new("Запустить")).clicked() {
                            self.cmds.push(Cmd::RustRun);
                            ui.close_menu();
                        }
                        if ui.add_enabled(self.job.is_none(), egui::Button::new("Собрать (release)")).clicked() {
                            self.cmds.push(Cmd::RustBuild);
                            ui.close_menu();
                        }
                        if ui.add_enabled(self.job.is_some(), egui::Button::new("Остановить")).clicked() {
                            self.cmds.push(Cmd::RustStop);
                            ui.close_menu();
                        }
                    });
                    if ui.button("Языки программирования...").clicked() {
                        self.check_languages();
                        self.show_langs = true;
                        ui.close_menu();
                    }
                });
                ui.add_enabled_ui(!playing, |ui| {
                    if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Отменить")).on_hover_text("Ctrl+Z").clicked() {
                        self.cmds.push(Cmd::Undo);
                    }
                    if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("Повторить")).on_hover_text("Ctrl+Y").clicked() {
                        self.cmds.push(Cmd::Redo);
                    }
                });
                ui.separator();
                if playing {
                    if ui.add(egui::Button::new("■  Стоп").fill(Color32::from_rgb(150, 50, 50))).clicked() {
                        self.cmds.push(Cmd::Stop);
                    }
                } else if ui.add(egui::Button::new("▶  Играть").fill(Color32::from_rgb(40, 120, 60))).clicked() {
                    self.cmds.push(Cmd::Play);
                }
                if ui.add_enabled(!playing, egui::Button::new("Экспорт игры")).clicked() {
                    self.cmds.push(Cmd::Export);
                }
                ui.separator();
                ui.label("Сцена:");
                let mut chosen = None;
                ui.add_enabled_ui(!playing, |ui| {
                    egui::ComboBox::from_id_salt("scene").selected_text(&self.scene_name).show_ui(ui, |ui| {
                        for s in &self.scenes {
                            if ui.selectable_label(*s == self.scene_name, s).clicked() {
                                chosen = Some(s.clone());
                            }
                        }
                    });
                    ui.add(egui::TextEdit::singleline(&mut self.new_scene_name).hint_text("новая сцена").desired_width(110.0));
                    ui.checkbox(&mut self.new_scene_3d, "3D");
                    if ui.button("+").clicked() && !self.new_scene_name.trim().is_empty() {
                        self.cmds.push(Cmd::NewScene(std::mem::take(&mut self.new_scene_name), self.new_scene_3d));
                    }
                });
                if let Some(s) = chosen.filter(|s| *s != self.scene_name) {
                    self.cmds.push(Cmd::SwitchScene(s));
                }
                ui.separator();
                let star = if self.is_dirty() { " *" } else { "" };
                ui.label(format!("{}{}", self.project.name, star));
            });
        });

        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(if playing { "Идёт игра. Управление как в готовой игре." } else { "ЛКМ - выбрать и двигать, колесо - масштаб, ПКМ или средняя кнопка - сдвиг. 3D: W двигать, E вращать, R размер, F к объекту" });
                ui.separator();
                if self.scene.mode3d && !playing {
                    ui.label(["Инструмент: двигать", "Инструмент: вращать", "Инструмент: размер"][self.tool3 as usize % 3]);
                    ui.separator();
                }
                ui.label(&self.status);
            });
        });

        egui::TopBottomPanel::bottom("bottom").resizable(true).default_height(190.0).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::Console, "Консоль");
                ui.selectable_value(&mut self.tab, Tab::Assets, "Ресурсы");
                ui.selectable_value(&mut self.tab, Tab::Script, "Скрипт");
            });
            ui.separator();
            match self.tab {
                Tab::Console => {
                    ui.horizontal(|ui| {
                        if ui.button("Очистить").clicked() {
                            self.console.clear();
                        }
                    });
                    egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                        for l in &self.console {
                            ui.label(egui::RichText::new(l).monospace());
                        }
                    });
                }
                Tab::Assets => self.assets_ui(ui),
                Tab::Script => self.script_ui(ui),
            }
        });

        egui::SidePanel::left("hierarchy").default_width(210.0).show(ctx, |ui| self.hierarchy_ui(ui, playing));
        egui::SidePanel::right("inspector").default_width(290.0).show(ctx, |ui| {
            ui.add_enabled_ui(!playing, |ui| self.inspector_ui(ui));
        });

        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            let rect = ui.available_rect_before_wrap();
            self.viewport = rect;
            let resp = ui.allocate_rect(rect, Sense::click_and_drag());
            if !playing {
                self.viewport_input(ui, &resp);
            }
        });

        self.projects_window(ctx);
        self.languages_window(ctx);
    }

    fn viewport_input(&mut self, ui: &egui::Ui, resp: &egui::Response) {
        if self.scene.mode3d {
            return self.viewport_input_3d(ui, resp);
        }
        // zoom
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                self.cam_zoom = (self.cam_zoom * (1.0 + scroll * 0.002)).clamp(0.05, 20.0);
            }
        }
        // pan
        let pan = resp.dragged_by(egui::PointerButton::Middle) || resp.dragged_by(egui::PointerButton::Secondary);
        if pan {
            let d = resp.drag_delta();
            self.cam_pos += Vec2::new(-d.x, d.y) * self.ppp / self.cam_zoom;
        }
        // tile painting: LMB paints, Shift+LMB erases
        if self.paint {
            if let Some(i) = self.selected.filter(|i| self.scene.entities[*i].tilemap.is_some()) {
                if resp.dragged_by(egui::PointerButton::Primary) || resp.clicked() {
                    if let Some(p) = resp.interact_pointer_pos() {
                        let w = self.screen_to_world(p);
                        let erase = ui.input(|i| i.modifiers.shift);
                        let brush = if erase { -1 } else { self.brush };
                        let e = &mut self.scene.entities[i];
                        let origin = Vec2::new(e.pos[0], e.pos[1]);
                        if let Some(m) = &mut e.tilemap {
                            let (x, y) = m.tile_at(origin, w);
                            m.set(x, y, brush);
                        }
                    }
                }
                return;
            }
        }
        // select
        if resp.drag_started_by(egui::PointerButton::Primary) || resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                self.selected = self.pick(self.screen_to_world(p));
            }
        }
        if resp.clicked() && resp.interact_pointer_pos().is_some_and(|p| self.pick(self.screen_to_world(p)).is_none()) {
            self.selected = None;
        }
        // move
        if resp.dragged_by(egui::PointerButton::Primary) {
            if let Some(i) = self.selected {
                let d = resp.drag_delta();
                let w = Vec2::new(d.x, -d.y) * self.ppp / self.cam_zoom;
                let e = &mut self.scene.entities[i];
                e.pos[0] += w.x;
                e.pos[1] += w.y;
            }
        }
        // delete / duplicate with the keyboard (not while typing)
        if !ui.ctx().wants_keyboard_input() {
            if ui.input(|i| i.key_pressed(Key::Delete)) {
                self.delete_selected();
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::D)) {
                self.duplicate_selected();
            }
        }
    }

    fn delete_selected(&mut self) {
        if let Some(i) = self.selected.take() {
            self.scene.entities.remove(i);
        }
    }

    fn duplicate_selected(&mut self) {
        if let Some(i) = self.selected {
            let mut e = self.scene.entities[i].clone();
            e.name = format!("{} копия", e.name);
            if e.is_3d() {
                e.pos[0] += 1.0;
            } else {
                e.pos[0] += 24.0;
                e.pos[1] -= 24.0;
            }
            self.scene.entities.push(e);
            self.selected = Some(self.scene.entities.len() - 1);
        }
    }

    fn unique_name(&self, base: &str) -> String {
        let mut n = 1;
        loop {
            let name = format!("{base} {n}");
            if !self.scene.entities.iter().any(|e| e.name == name) {
                return name;
            }
            n += 1;
        }
    }

    fn add_entity_3d(&mut self, mut e: EntityData) {
        let t = self.orbit.target;
        e.pos = [t.x, t.y.max(0.5), t.z];
        self.scene.entities.push(e);
        self.selected = Some(self.scene.entities.len() - 1);
    }

    fn hier_buttons_3d(&mut self, ui: &mut egui::Ui) {
        let white = [0.85, 0.85, 0.9, 1.0];
        for (label, base, shape, scale) in [("+ Куб", "Куб", MeshShape::Cube, [1.0; 3]), ("+ Сфера", "Сфера", MeshShape::Sphere, [1.0; 3]), ("+ Плоскость", "Плоскость", MeshShape::Plane, [6.0, 1.0, 6.0])] {
            if ui.button(label).clicked() {
                let name = self.unique_name(base);
                self.add_entity_3d(EntityData::model(&name, shape, [0.0; 3], scale, white));
            }
        }
        if ui.button("+ Физ. куб").clicked() {
            let name = self.unique_name("Физ. куб");
            let mut e = EntityData::model(&name, MeshShape::Cube, [0.0; 3], [1.0; 3], [0.9, 0.55, 0.3, 1.0]);
            e.body3 = Some(Body3Data { kind: BodyKindData::Dynamic, shape: Shape3Data::Box, restitution: 0.2, friction: 0.5, lock_rotation: false });
            self.add_entity_3d(e);
        }
        if ui.button("+ Свет").clicked() {
            let mut e = EntityData::new(self.unique_name("Свет"));
            e.rot3 = [-50.0, -30.0, 0.0];
            e.light = Some(LightData { color: [1.0; 3], ambient: [0.25; 3] });
            self.add_entity_3d(e);
        }
        if ui.button("+ Камера").clicked() {
            let mut e = EntityData::new(self.unique_name("Камера"));
            e.rot3 = [-20.0, 0.0, 0.0];
            e.camera3 = Some(Camera3Data { fov: 60.0 });
            self.add_entity_3d(e);
        }
        if ui.button("+ Текст (интерфейс)").clicked() {
            let mut e = EntityData::new(self.unique_name("Текст"));
            e.pos = [20.0, 20.0, 5.0];
            e.text = Some(TextData { content: "Привет!".into(), size: 28.0, color: [1.0; 4], screen_space: true });
            self.scene.entities.push(e);
            self.selected = Some(self.scene.entities.len() - 1);
        }
    }

    fn viewport_input_3d(&mut self, ui: &egui::Ui, resp: &egui::Response) {
        use brutal_engine::glam::Vec3;
        let shift = ui.input(|i| i.modifiers.shift);
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                self.orbit.dist = (self.orbit.dist * (-scroll * 0.002).exp()).clamp(0.5, 500.0);
            }
        }
        let d = resp.drag_delta();
        if resp.dragged_by(egui::PointerButton::Secondary) {
            self.orbit.yaw -= d.x * 0.005;
            self.orbit.pitch = (self.orbit.pitch - d.y * 0.005).clamp(-1.5, 1.5);
        }
        if resp.dragged_by(egui::PointerButton::Middle) {
            let rot = self.orbit.rotation();
            let k = self.orbit.dist * 0.0015;
            self.orbit.target += (-(rot * Vec3::X) * d.x + (rot * Vec3::Y) * d.y) * k;
        }
        // select
        if resp.drag_started_by(egui::PointerButton::Primary) || resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                let (o, dir) = self.ray_at(p);
                self.selected = self.pick3(o, dir);
                self.drag_hit = self.selected.and_then(|i| {
                    let y = self.scene.entities[i].pos[1];
                    (dir.y.abs() > 1e-4).then(|| (y - o.y) / dir.y).filter(|t| *t > 0.0).map(|t| o + dir * t)
                });
            }
        }
        // move on the ground plane of the object; Shift moves it up and down
        if resp.dragged_by(egui::PointerButton::Primary) {
            if let (Some(i), Some(p)) = (self.selected, resp.interact_pointer_pos()) {
                if self.tool3 == 1 {
                    let e = &mut self.scene.entities[i];
                    e.rot3[1] += d.x * 0.5;
                    e.rot3[0] += d.y * 0.5;
                } else if self.tool3 == 2 {
                    let e = &mut self.scene.entities[i];
                    let k = (1.0 - d.y * 0.005).max(0.05);
                    for v in &mut e.scale3 {
                        *v = (*v * k).max(0.01);
                    }
                } else if shift {
                    self.scene.entities[i].pos[1] -= d.y * self.orbit.dist * 0.002;
                } else if let Some(last) = self.drag_hit {
                    let (o, dir) = self.ray_at(p);
                    let y = self.scene.entities[i].pos[1];
                    if dir.y.abs() > 1e-4 {
                        let t = (y - o.y) / dir.y;
                        if t > 0.0 {
                            let hit = o + dir * t;
                            let e = &mut self.scene.entities[i];
                            e.pos[0] += hit.x - last.x;
                            e.pos[2] += hit.z - last.z;
                            self.drag_hit = Some(hit);
                        }
                    }
                }
            }
        }
        if !ui.ctx().wants_keyboard_input() {
            if ui.input(|i| i.key_pressed(Key::Delete)) {
                self.delete_selected();
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::D)) {
                self.duplicate_selected();
            }
            if ui.input(|i| i.key_pressed(Key::W)) {
                self.tool3 = 0;
            }
            if ui.input(|i| i.key_pressed(Key::E)) {
                self.tool3 = 1;
            }
            if ui.input(|i| i.key_pressed(Key::R)) {
                self.tool3 = 2;
            }
            if ui.input(|i| i.key_pressed(Key::F)) {
                if let Some(e) = self.selected.and_then(|i| self.scene.entities.get(i)) {
                    self.orbit.target = Vec3::from_array(e.pos);
                }
            }
        }
    }

    fn inspector_3d(&mut self, ui: &mut egui::Ui, i: usize, images: &[String], scripts: &[String], langs: &[brutal_engine::extscript::Language], new_ext: &mut String) {
        let mut cmds = Vec::new();
        let e = &mut self.scene.entities[i];
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            row(ui, "Имя", |ui| {
                ui.text_edit_singleline(&mut e.name);
            });
            ui.separator();
            if e.is_3d() {
                row(ui, "Позиция", |ui| {
                    for v in &mut e.pos {
                        drag(ui, v, 0.05);
                    }
                });
                row(ui, "Поворот", |ui| {
                    for v in &mut e.rot3 {
                        drag(ui, v, 0.5);
                    }
                });
                if e.mesh.is_some() || e.body3.is_some() {
                    row(ui, "Размер", |ui| {
                        for v in &mut e.scale3 {
                            drag(ui, v, 0.02);
                        }
                    });
                }
            } else {
                row(ui, "Позиция", |ui| {
                    drag(ui, &mut e.pos[0], 1.0);
                    drag(ui, &mut e.pos[1], 1.0);
                });
            }

            let mut has = e.mesh.is_some();
            if ui.checkbox(&mut has, "Модель").changed() {
                e.mesh = has.then_some(Mesh3Data { shape: MeshShape::Cube, color: [1.0; 4], texture: None });
            }
            if let Some(m) = &mut e.mesh {
                row(ui, "Форма", |ui| {
                    ui.selectable_value(&mut m.shape, MeshShape::Cube, "Куб");
                    ui.selectable_value(&mut m.shape, MeshShape::Sphere, "Сфера");
                    ui.selectable_value(&mut m.shape, MeshShape::Plane, "Плоскость");
                });
                row(ui, "Цвет", |ui| color_edit(ui, &mut m.color));
                row(ui, "Картинка", |ui| {
                    let cur = m.texture.clone().unwrap_or_else(|| "(цвет)".into());
                    egui::ComboBox::from_id_salt("tex3").selected_text(cur).show_ui(ui, |ui| {
                        ui.selectable_value(&mut m.texture, None, "(цвет)");
                        for p in images {
                            ui.selectable_value(&mut m.texture, Some(p.clone()), p);
                        }
                    });
                });
            }

            let mut has = e.light.is_some();
            if ui.checkbox(&mut has, "Свет (солнце, светит вдоль поворота)").changed() {
                e.light = has.then_some(LightData { color: [1.0; 3], ambient: [0.25; 3] });
            }
            if let Some(l) = &mut e.light {
                row(ui, "Цвет", |ui| {
                    let mut c = [l.color[0], l.color[1], l.color[2], 1.0];
                    color_edit(ui, &mut c);
                    l.color = [c[0], c[1], c[2]];
                });
                row(ui, "Фон. свет", |ui| {
                    drag(ui, &mut l.ambient[0], 0.01);
                    l.ambient = [l.ambient[0].clamp(0.0, 1.0); 3];
                });
            }

            let mut has = e.camera3.is_some();
            if ui.checkbox(&mut has, "Камера").changed() {
                e.camera3 = has.then_some(Camera3Data { fov: 60.0 });
            }
            if let Some(c) = &mut e.camera3 {
                row(ui, "Угол обзора", |ui| {
                    ui.add(egui::DragValue::new(&mut c.fov).speed(0.5).range(20.0..=120.0));
                });
            }

            let mut has = e.body3.is_some();
            if ui.checkbox(&mut has, "Физика").changed() {
                e.body3 = has.then_some(Body3Data { kind: BodyKindData::Dynamic, shape: Shape3Data::Box, restitution: 0.1, friction: 0.5, lock_rotation: false });
            }
            if let Some(b) = &mut e.body3 {
                row(ui, "Тип", |ui| {
                    ui.selectable_value(&mut b.kind, BodyKindData::Dynamic, "Падает");
                    ui.selectable_value(&mut b.kind, BodyKindData::Fixed, "Стоит");
                    ui.selectable_value(&mut b.kind, BodyKindData::Kinematic, "Двигается скриптом");
                });
                row(ui, "Форма", |ui| {
                    ui.selectable_value(&mut b.shape, Shape3Data::Box, "Ящик");
                    ui.selectable_value(&mut b.shape, Shape3Data::Sphere, "Шар");
                    ui.selectable_value(&mut b.shape, Shape3Data::Capsule, "Капсула");
                });
                row(ui, "Упругость", |ui| {
                    ui.add(egui::DragValue::new(&mut b.restitution).speed(0.01).range(0.0..=1.5));
                });
                row(ui, "Трение", |ui| {
                    ui.add(egui::DragValue::new(&mut b.friction).speed(0.01).range(0.0..=3.0));
                });
                ui.checkbox(&mut b.lock_rotation, "Не вращается");
            }

            if let Some(t) = &mut e.text {
                ui.separator();
                ui.label("Текст на экране");
                ui.text_edit_multiline(&mut t.content);
                row(ui, "Размер", |ui| drag(ui, &mut t.size, 0.5));
                row(ui, "Цвет", |ui| color_edit(ui, &mut t.color));
            }

            ui.separator();
            ui.label("Скрипт (в 3D только Rhai)");
            row(ui, "Файл", |ui| {
                let cur = e.script.clone().unwrap_or_else(|| "(нет)".into());
                egui::ComboBox::from_id_salt("script3").selected_text(cur).show_ui(ui, |ui| {
                    ui.selectable_value(&mut e.script, None, "(нет)");
                    for p in scripts.iter().filter(|p| p.ends_with(".rhai")) {
                        ui.selectable_value(&mut e.script, Some(p.clone()), p);
                    }
                });
            });
            let _ = langs;
            ui.horizontal(|ui| {
                if let Some(s) = e.script.clone() {
                    if ui.button("Править скрипт").clicked() {
                        cmds.push(Cmd::OpenScript(s));
                    }
                }
                if ui.button("Новый скрипт").clicked() {
                    *new_ext = "rhai".into();
                    cmds.push(Cmd::NewScript(e.name.replace(' ', "_"), "rhai".into()));
                }
            });
        });
        self.cmds.extend(cmds);
    }

    fn add_entity(&mut self, mut e: EntityData) {
        e.pos[0] = self.cam_pos.x;
        e.pos[1] = self.cam_pos.y;
        self.scene.entities.push(e);
        self.selected = Some(self.scene.entities.len() - 1);
    }

    fn hierarchy_ui(&mut self, ui: &mut egui::Ui, playing: bool) {
        ui.heading("Объекты");
        ui.add_enabled_ui(!playing, |ui| {
            ui.horizontal_wrapped(|ui| {
                if self.scene.mode3d {
                    self.hier_buttons_3d(ui);
                    return;
                }
                if ui.button("+ Спрайт").clicked() {
                    let name = self.unique_name("Спрайт");
                    self.add_entity(EntityData::sprite(&name, [0.0, 0.0], [64.0, 64.0], [0.8, 0.8, 0.9, 1.0]));
                }
                if ui.button("+ Текст").clicked() {
                    let mut e = EntityData::new(self.unique_name("Текст"));
                    e.text = Some(TextData { content: "Привет!".into(), size: 32.0, color: [1.0; 4], screen_space: false });
                    self.add_entity(e);
                }
                if ui.button("+ Камера").clicked() {
                    let mut e = EntityData::new(self.unique_name("Камера"));
                    e.camera = Some(CameraData { zoom: 1.0 });
                    self.add_entity(e);
                }
                if ui.button("+ Тело").clicked() {
                    let mut e = EntityData::sprite(&self.unique_name("Тело"), [0.0, 0.0], [48.0, 48.0], [0.9, 0.5, 0.3, 1.0]);
                    e.body = Some(BodyData { kind: BodyKindData::Dynamic, shape: ShapeData::Rect, restitution: 0.2, friction: 0.5, lock_rotation: false });
                    self.add_entity(e);
                }
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(self.selected.is_some(), egui::Button::new("Дублировать")).clicked() {
                    self.duplicate_selected();
                }
                if ui.add_enabled(self.selected.is_some(), egui::Button::new("Удалить")).clicked() {
                    self.delete_selected();
                }
            });
        });
        ui.separator();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (i, e) in self.scene.entities.iter().enumerate() {
                let mut tags = String::new();
                if e.camera.is_some() || e.camera3.is_some() {
                    tags += " [кам]";
                }
                if e.mesh.is_some() {
                    tags += " [мод]";
                }
                if e.light.is_some() {
                    tags += " [свет]";
                }
                if e.body3.is_some() {
                    tags += " [физ]";
                }
                if e.body.is_some() {
                    tags += " [физ]";
                }
                if e.script.is_some() {
                    tags += " [скр]";
                }
                if ui.selectable_label(self.selected == Some(i), format!("{}{}", e.name, tags)).clicked() && !playing {
                    self.selected = Some(i);
                }
            }
        });
    }

    fn inspector_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Свойства");
        ui.separator();
        let images = self.images.clone();
        let scripts = self.scripts.clone();
        let langs = self.langs.clone();
        let mut new_ext = self.new_script_ext.clone();
        let Some(i) = self.selected.filter(|i| *i < self.scene.entities.len()) else {
            ui.label("Сцена");
            row(ui, "Название", |ui| {
                ui.text_edit_singleline(&mut self.scene.name);
            });
            row(ui, "Цвет фона", |ui| color_edit(ui, &mut self.scene.background));
            ui.label(if self.scene.mode3d { "Режим: 3D" } else { "Режим: 2D" });
            ui.separator();
            ui.label("Игра");
            row(ui, "Название", |ui| {
                ui.text_edit_singleline(&mut self.project.name);
            });
            row(ui, "Главная сцена", |ui| {
                egui::ComboBox::from_id_salt("main_scene").selected_text(&self.project.main_scene).show_ui(ui, |ui| {
                    for s in &self.scenes {
                        ui.selectable_value(&mut self.project.main_scene, s.clone(), s);
                    }
                });
            });
            row(ui, "Окно", |ui| {
                ui.add(egui::DragValue::new(&mut self.project.window_width).range(200..=4096));
                ui.label("x");
                ui.add(egui::DragValue::new(&mut self.project.window_height).range(200..=4096));
            });
            ui.separator();
            ui.weak("Кликните по объекту на сцене, чтобы изменить его.");
            return;
        };

        if self.scene.mode3d {
            self.inspector_3d(ui, i, &images, &scripts, &langs, &mut new_ext);
            self.new_script_ext = new_ext;
            return;
        }
        let mut cmds = Vec::new();
        let e = &mut self.scene.entities[i];
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            row(ui, "Имя", |ui| {
                ui.text_edit_singleline(&mut e.name);
            });
            ui.separator();
            row(ui, "Позиция", |ui| {
                drag(ui, &mut e.pos[0], 1.0);
                drag(ui, &mut e.pos[1], 1.0);
            });
            row(ui, "Слой (z)", |ui| drag(ui, &mut e.pos[2], 0.1));
            row(ui, "Поворот", |ui| drag(ui, &mut e.rotation, 0.5));
            row(ui, "Масштаб", |ui| {
                drag(ui, &mut e.scale[0], 0.01);
                drag(ui, &mut e.scale[1], 0.01);
            });

            // sprite
            let mut has = e.sprite.is_some();
            if ui.checkbox(&mut has, "Спрайт").changed() {
                e.sprite = has.then_some(SpriteData { texture: None, size: [64.0, 64.0], color: [1.0; 4] });
            }
            if let Some(s) = &mut e.sprite {
                row(ui, "Картинка", |ui| {
                    let cur = s.texture.clone().unwrap_or_else(|| "(цвет)".into());
                    egui::ComboBox::from_id_salt("tex").selected_text(cur).show_ui(ui, |ui| {
                        ui.selectable_value(&mut s.texture, None, "(цвет)");
                        for p in &images {
                            ui.selectable_value(&mut s.texture, Some(p.clone()), p);
                        }
                    });
                });
                row(ui, "Размер", |ui| {
                    drag(ui, &mut s.size[0], 1.0);
                    drag(ui, &mut s.size[1], 1.0);
                });
                row(ui, "Цвет", |ui| color_edit(ui, &mut s.color));
                let mut has_anim = e.anim.is_some();
                if ui.checkbox(&mut has_anim, "Анимация (лист кадров)").changed() {
                    e.anim = has_anim.then(AnimData::default);
                }
                if let Some(a) = &mut e.anim {
                    row(ui, "Столбцов/строк", |ui| {
                        ui.add(egui::DragValue::new(&mut a.cols).range(1..=64));
                        ui.add(egui::DragValue::new(&mut a.rows).range(1..=64));
                    });
                    row(ui, "Кадры с/шт.", |ui| {
                        ui.add(egui::DragValue::new(&mut a.first).range(0..=4095));
                        ui.add(egui::DragValue::new(&mut a.frames).range(1..=4096));
                    });
                    row(ui, "Кадров/сек", |ui| drag(ui, &mut a.fps, 0.1));
                    ui.checkbox(&mut a.looping, "Повторять");
                }
            }

            // tilemap
            let mut has_map = e.tilemap.is_some();
            if ui.checkbox(&mut has_map, "Тайлкарта").changed() {
                e.tilemap = has_map.then(|| TilemapData::new(16, 10));
                self.paint = has_map;
            }
            if let Some(m) = &mut e.tilemap {
                row(ui, "Картинка", |ui| {
                    let cur = m.texture.clone().unwrap_or_else(|| "(цвета)".into());
                    egui::ComboBox::from_id_salt("maptex").selected_text(cur).show_ui(ui, |ui| {
                        ui.selectable_value(&mut m.texture, None, "(цвета)");
                        for p in &images {
                            ui.selectable_value(&mut m.texture, Some(p.clone()), p);
                        }
                    });
                });
                row(ui, "Лист: столб./строк", |ui| {
                    ui.add(egui::DragValue::new(&mut m.sheet_cols).range(1..=64));
                    ui.add(egui::DragValue::new(&mut m.sheet_rows).range(1..=64));
                });
                row(ui, "Размер тайла", |ui| {
                    drag(ui, &mut m.tile[0], 1.0);
                    drag(ui, &mut m.tile[1], 1.0);
                });
                let (mut w, mut h) = (m.width, m.height);
                row(ui, "Карта: ширина/высота", |ui| {
                    ui.add(egui::DragValue::new(&mut w).range(1..=500));
                    ui.add(egui::DragValue::new(&mut h).range(1..=500));
                });
                if (w, h) != (m.width, m.height) {
                    m.resize(w, h);
                }
                ui.checkbox(&mut m.solid, "Твёрдая (физика упирается в тайлы)");
                ui.checkbox(&mut self.paint, "Рисовать (ЛКМ - рисовать, Shift+ЛКМ - стирать)");
                let n = (m.sheet_cols * m.sheet_rows) as i32;
                ui.horizontal_wrapped(|ui| {
                    for t in 0..n.min(256) {
                        if ui.selectable_label(self.brush == t, t.to_string()).clicked() {
                            self.brush = t;
                        }
                    }
                });
                if ui.button("Очистить карту").clicked() {
                    m.tiles.iter_mut().for_each(|t| *t = -1);
                }
            }

            // text
            let mut has = e.text.is_some();
            if ui.checkbox(&mut has, "Текст").changed() {
                e.text = has.then(|| TextData { content: "Текст".into(), size: 32.0, color: [1.0; 4], screen_space: false });
            }
            if let Some(t) = &mut e.text {
                ui.text_edit_multiline(&mut t.content);
                row(ui, "Размер", |ui| drag(ui, &mut t.size, 0.5));
                row(ui, "Цвет", |ui| color_edit(ui, &mut t.color));
                ui.checkbox(&mut t.screen_space, "Привязан к экрану (интерфейс)");
            }

            // camera
            let mut has = e.camera.is_some();
            if ui.checkbox(&mut has, "Камера").changed() {
                e.camera = has.then_some(CameraData { zoom: 1.0 });
            }
            if let Some(c) = &mut e.camera {
                row(ui, "Масштаб", |ui| {
                    ui.add(egui::DragValue::new(&mut c.zoom).speed(0.01).range(0.05..=20.0));
                });
            }

            // physics
            let mut has = e.body.is_some();
            if ui.checkbox(&mut has, "Физика").changed() {
                e.body = has.then_some(BodyData { kind: BodyKindData::Dynamic, shape: ShapeData::Rect, restitution: 0.0, friction: 0.5, lock_rotation: false });
            }
            if let Some(b) = &mut e.body {
                row(ui, "Тип", |ui| {
                    ui.selectable_value(&mut b.kind, BodyKindData::Dynamic, "Падает");
                    ui.selectable_value(&mut b.kind, BodyKindData::Fixed, "Стоит");
                    ui.selectable_value(&mut b.kind, BodyKindData::Kinematic, "Двигается скриптом");
                });
                row(ui, "Форма", |ui| {
                    ui.selectable_value(&mut b.shape, ShapeData::Rect, "Прямоугольник");
                    ui.selectable_value(&mut b.shape, ShapeData::Circle, "Круг");
                });
                row(ui, "Упругость", |ui| {
                    ui.add(egui::DragValue::new(&mut b.restitution).speed(0.01).range(0.0..=1.5));
                });
                row(ui, "Трение", |ui| {
                    ui.add(egui::DragValue::new(&mut b.friction).speed(0.01).range(0.0..=3.0));
                });
                ui.checkbox(&mut b.lock_rotation, "Не вращается");
            }

            // script
            ui.separator();
            ui.label("Скрипт");
            row(ui, "Файл", |ui| {
                let cur = e.script.clone().unwrap_or_else(|| "(нет)".into());
                egui::ComboBox::from_id_salt("script").selected_text(cur).show_ui(ui, |ui| {
                    ui.selectable_value(&mut e.script, None, "(нет)");
                    for p in &scripts {
                        ui.selectable_value(&mut e.script, Some(p.clone()), p);
                    }
                });
            });
            ui.horizontal(|ui| {
                if let Some(s) = e.script.clone() {
                    if ui.button("Править скрипт").clicked() {
                        cmds.push(Cmd::OpenScript(s));
                    }
                }
                egui::ComboBox::from_id_salt("newlang").selected_text(lang_label(&langs, &new_ext)).width(90.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut new_ext, "rhai".to_owned(), "Rhai");
                    for l in &langs {
                        ui.selectable_value(&mut new_ext, l.ext.clone(), &l.name);
                    }
                });
                if ui.button("Новый скрипт").clicked() {
                    let name = e.name.replace(' ', "_");
                    cmds.push(Cmd::NewScript(name, new_ext.clone()));
                }
            });
        });
        self.new_script_ext = new_ext;
        self.cmds.extend(cmds);
    }

    fn assets_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Перетащите файлы в окно или укажите путь:");
            ui.add(egui::TextEdit::singleline(&mut self.import_path).desired_width(300.0));
            if ui.button("Добавить").clicked() && !self.import_path.trim().is_empty() {
                self.cmds.push(Cmd::Import(self.import_path.trim().into()));
                self.import_path.clear();
            }
            ui.label(format!("Папка проекта: {}", self.root.display()));
        });
        ui.separator();
        ui.columns(2, |cols| {
            cols[0].label("Картинки (assets/)");
            egui::ScrollArea::vertical().id_salt("imgs").show(&mut cols[0], |ui| {
                for p in &self.images {
                    ui.label(p);
                }
                if self.images.is_empty() {
                    ui.weak("пока пусто - перетащите png или jpg сюда");
                }
            });
            cols[1].label("Скрипты (scripts/)");
            let mut open = None;
            egui::ScrollArea::vertical().id_salt("scr").show(&mut cols[1], |ui| {
                for p in &self.scripts {
                    if ui.link(p).clicked() {
                        open = Some(p.clone());
                    }
                }
            });
            if let Some(p) = open {
                self.cmds.push(Cmd::OpenScript(p));
            }
        });
    }

    fn script_ui(&mut self, ui: &mut egui::Ui) {
        let Some((path, text, dirty)) = &mut self.open_script else {
            ui.weak("Выберите объект со скриптом и нажмите «Править скрипт», либо откройте файл во вкладке «Ресурсы».");
            return;
        };
        ui.horizontal(|ui| {
            ui.label(format!("{}{}", path, if *dirty { " *" } else { "" }));
            if ui.button("Сохранить скрипт").clicked() {
                self.cmds.push(Cmd::Save);
            }
        });
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if ui.add(egui::TextEdit::multiline(text).code_editor().desired_width(f32::INFINITY).desired_rows(8)).changed() {
                *dirty = true;
            }
        });
    }

    fn projects_window(&mut self, ctx: &egui::Context) {
        if !self.show_projects {
            return;
        }
        let mut open = true;
        egui::Window::new("Проекты").open(&mut open).collapsible(false).default_width(420.0).show(ctx, |ui| {
            ui.label(format!("Папка проектов: {}", project::projects_dir().display()));
            ui.separator();
            let mut chosen = None;
            for p in &self.recent {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if ui.button(&name).clicked() {
                    chosen = Some(p.clone());
                }
            }
            if let Some(p) = chosen {
                self.cmds.push(Cmd::OpenProject(p));
                self.show_projects = false;
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.text_edit_singleline(&mut self.new_project_name);
                if ui.button("Создать проект").clicked() {
                    self.cmds.push(Cmd::NewProject(self.new_project_name.clone()));
                    self.show_projects = false;
                }
            });
        });
        if !open {
            self.show_projects = false;
        }
    }

    fn languages_window(&mut self, ctx: &egui::Context) {
        if !self.show_langs {
            return;
        }
        let mut open = true;
        egui::Window::new("Языки программирования").open(&mut open).collapsible(false).default_width(520.0).show(ctx, |ui| {
            ui.label("Скрипты можно писать на любом языке, который установлен на компьютере. Rhai встроен и ставить ничего не нужно.");
            ui.separator();
            egui::Grid::new("langs").striped(true).show(ui, |ui| {
                ui.strong("Язык");
                ui.strong("Файлы");
                ui.strong("Команда");
                ui.strong("Установлен");
                ui.end_row();
                ui.label("Rhai");
                ui.label(".rhai");
                ui.label("(встроен)");
                ui.colored_label(Color32::from_rgb(90, 200, 110), "да");
                ui.end_row();
                for l in &self.langs {
                    ui.label(&l.name);
                    ui.label(format!(".{}", l.ext));
                    ui.label(&l.command);
                    match self.lang_status.iter().find(|(e, _)| *e == l.ext) {
                        Some((_, true)) => ui.colored_label(Color32::from_rgb(90, 200, 110), "да"),
                        Some((_, false)) => ui.colored_label(Color32::from_rgb(230, 90, 90), "нет, установите и добавьте в PATH"),
                        None => ui.label("?"),
                    };
                    ui.end_row();
                }
            });
            ui.separator();
            if ui.button("Проверить ещё раз").clicked() {
                self.check_languages();
            }
            ui.add_space(4.0);
            ui.weak("Другой язык (Ruby, Lua, PHP...): добавьте его в файл languages.json в папке проекта, см. docs/LANGUAGES.md.");
        });
        if !open {
            self.show_langs = false;
        }
    }
}
