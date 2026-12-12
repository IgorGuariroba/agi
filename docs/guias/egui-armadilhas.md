# Armadilhas de `egui` e `egui_kittest`

Invariantes aprendidas no `crates/agi-ui/` para evitar falhas de clique, recorte e loops infinitos nos testes headless.

## 1. Painéis aninhados dentro de `SidePanel`

Quando um `SidePanel` usa `TopBottomPanel::show_inside` ou `CentralPanel::show_inside`, coloque **todo** o conteúdo interno dentro de painéis (`TopBottomPanel::top`, `TopBottomPanel::bottom` e `CentralPanel::default`), sem misturar widgets soltos diretamente no `ui` do `SidePanel`. Misturar widgets soltos com `show_inside` faz o `CentralPanel` sobrepor painéis inferiores e engolir cliques.

## 2. `ui.horizontal_centered` em linhas sem altura fixa

Dentro de `TopBottomPanel::top` ou listas verticais, `ui.horizontal_centered` expande para ocupar toda a altura restante do contêiner e empurra widgets seguintes para fora da área clicável. Fixe a altura explicitamente:

```rust
ui.allocate_ui_with_layout(
    egui::Vec2::new(ui.available_width(), 28.0),
    egui::Layout::left_to_right(egui::Align::Center),
    |ui| { /* ... */ },
);
```

## 3. `ScrollArea` dentro de `TopBottomPanel::bottom`

Um `ScrollArea` com `auto_shrink([false, true])` dentro de `TopBottomPanel::bottom` pode colapsar para a altura mínima e recortar botões na base. Defina `min_scrolled_height` proporcional ao número de itens visíveis e reserve explicitamente a altura de botões abaixo da lista (como paginação).

## 4. Animações contínuas e `Harness::run()`

`egui::Spinner` e `ctx.request_repaint_after(...)` contínuos fazem `Harness::run()` do `egui_kittest` falhar com `exceeded max_steps (4)` sempre que houver um **Turno** em andamento. Para indicadores sempre visíveis durante o streaming (como o anel de `Trabalhando`), desenhe com `ui.painter()` baseado no relógio/eventos já entregues pelo daemon em vez de agendar repaints contínuos.

## 5. Cartões clicáveis com botões internos e popovers

- Registre o `ui.interact(rect_previo, id, Sense::click())` do fundo do cartão **antes** de desenhar os botões filhos (usando o `Rect` salvo do quadro anterior em `ctx.data`). Registrar depois coloca o fundo por cima na ordem de hit-test e rouba cliques dos botões internos.
- Oculte popovers de pré-visualização de hover enquanto `egui::Popup::is_any_open(ctx)` for verdadeiro para não sobrepor menus de contexto.
- Em popovers ancorados no rodapé da barra lateral, use `.pivot(egui::Align2::LEFT_BOTTOM)` com `ancora.top() - 8.0` para manter o popover colado ao botão independentemente da altura do conteúdo.
