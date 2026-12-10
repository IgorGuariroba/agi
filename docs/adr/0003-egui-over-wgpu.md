# UI em egui sobre wgpu, não gpui nem iced

A interface usa egui com backend wgpu: Rust puro, modo imediato, renderização GPU e nenhum WebKit. Considerado: gpui (renderer do Zed), mais polido, mas com API instável e pouco documentado fora do Zed; e iced, que exige mais cerimônia para o mesmo resultado. Escolhido egui por ser o caminho mais curto até um MVP mínimo.
