use super::*;

#[test]
fn test_decode_halfblocks_produces_correct_dimensions_and_colors() {
    let temp_dir = std::env::temp_dir();
    let img_path = temp_dir.join("test_cover_sample.png");

    let mut img = image::RgbImage::new(4, 4);
    for x in 0..4 {
        for y in 0..4 {
            img.put_pixel(x, y, image::Rgb([255, 0, 0]));
        }
    }
    img.save(&img_path).expect("save test image");

    let lines = decode_halfblocks(&img_path, 4, 2).expect("decoded");
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].spans.len(), 4);
    assert_eq!(lines[0].spans[0].content, "▀");
    assert_eq!(lines[0].spans[0].style.fg, Some(Color::Rgb(255, 0, 0)));
    assert_eq!(lines[0].spans[0].style.bg, Some(Color::Rgb(255, 0, 0)));

    let _ = std::fs::remove_file(img_path);
}
