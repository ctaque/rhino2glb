//! Minimal geometry helpers, ported from engine/geometry/*.js.
//!
//! Matrices follow the original engine convention: row vectors (`p' = p * M`),
//! stored as 16 floats with the translation in elements 12..14. This layout is
//! identical to glTF's column-major `matrix`, so it can be written as-is.

pub const EPS: f64 = 0.000_000_01;

pub fn is_equal(a: f64, b: f64) -> bool {
    (b - a).abs() < EPS
}

pub fn is_negative(a: f64) -> bool {
    a < -EPS
}

pub fn is_lower(a: f64, b: f64) -> bool {
    b - a > EPS
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Vec2 {
    pub x: f64,
    pub y: f64,
}

impl Vec2 {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn approx_eq(&self, o: &Vec2) -> bool {
        is_equal(self.x, o.x) && is_equal(self.y, o.y)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub fn from_array(a: [f64; 3]) -> Self {
        Self::new(a[0], a[1], a[2])
    }

    pub fn add(&self, o: &Vec3) -> Vec3 {
        Vec3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }

    pub fn sub(&self, o: &Vec3) -> Vec3 {
        Vec3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }

    pub fn cross(&self, o: &Vec3) -> Vec3 {
        Vec3::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    pub fn scale(&self, s: f64) -> Vec3 {
        Vec3::new(self.x * s, self.y * s, self.z * s)
    }

    pub fn length(&self) -> f64 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }

    pub fn normalized(&self) -> Vec3 {
        let len = self.length();
        if len > 0.0 {
            self.scale(1.0 / len)
        } else {
            *self
        }
    }

    pub fn approx_eq(&self, o: &Vec3) -> bool {
        is_equal(self.x, o.x) && is_equal(self.y, o.y) && is_equal(self.z, o.z)
    }
}

/// Normal of the triangle (v0, v1, v2), counter-clockwise orientation.
pub fn triangle_normal(v0: &Vec3, v1: &Vec3, v2: &Vec3) -> Vec3 {
    let v = v1.sub(v0);
    let w = v2.sub(v0);
    v.cross(&w).normalized()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix(pub [f64; 16]);

impl Default for Matrix {
    fn default() -> Self {
        Self::identity()
    }
}

impl Matrix {
    pub fn identity() -> Self {
        Matrix([
            1.0, 0.0, 0.0, 0.0, //
            0.0, 1.0, 0.0, 0.0, //
            0.0, 0.0, 1.0, 0.0, //
            0.0, 0.0, 0.0, 1.0,
        ])
    }

    pub fn translation(x: f64, y: f64, z: f64) -> Self {
        Matrix([
            1.0, 0.0, 0.0, 0.0, //
            0.0, 1.0, 0.0, 0.0, //
            0.0, 0.0, 1.0, 0.0, //
            x, y, z, 1.0,
        ])
    }

    pub fn scaling(x: f64, y: f64, z: f64) -> Self {
        Matrix([
            x, 0.0, 0.0, 0.0, //
            0.0, y, 0.0, 0.0, //
            0.0, 0.0, z, 0.0, //
            0.0, 0.0, 0.0, 1.0,
        ])
    }

    /// Translation, rotation (quaternion x, y, z, w) and scale.
    pub fn compose_trs(t: Vec3, q: [f64; 4], s: Vec3) -> Self {
        let [qx, qy, qz, qw] = q;
        let (x2, y2, z2) = (qx + qx, qy + qy, qz + qz);
        let (xx, xy, xz) = (qx * x2, qx * y2, qx * z2);
        let (yy, yz, zz) = (qy * y2, qy * z2, qz * z2);
        let (wx, wy, wz) = (qw * x2, qw * y2, qw * z2);
        Matrix([
            (1.0 - (yy + zz)) * s.x,
            (xy + wz) * s.x,
            (xz - wy) * s.x,
            0.0,
            (xy - wz) * s.y,
            (1.0 - (xx + zz)) * s.y,
            (yz + wx) * s.y,
            0.0,
            (xz + wy) * s.z,
            (yz - wx) * s.z,
            (1.0 - (xx + yy)) * s.z,
            0.0,
            t.x,
            t.y,
            t.z,
            1.0,
        ])
    }

    pub fn is_identity(&self) -> bool {
        let id = Matrix::identity();
        self.0.iter().zip(id.0.iter()).all(|(a, b)| is_equal(*a, *b))
    }

    fn cofactors(&self) -> [f64; 12] {
        let m = &self.0;
        [
            m[0] * m[5] - m[1] * m[4],
            m[0] * m[6] - m[2] * m[4],
            m[0] * m[7] - m[3] * m[4],
            m[1] * m[6] - m[2] * m[5],
            m[1] * m[7] - m[3] * m[5],
            m[2] * m[7] - m[3] * m[6],
            m[8] * m[13] - m[9] * m[12],
            m[8] * m[14] - m[10] * m[12],
            m[8] * m[15] - m[11] * m[12],
            m[9] * m[14] - m[10] * m[13],
            m[9] * m[15] - m[11] * m[13],
            m[10] * m[15] - m[11] * m[14],
        ]
    }

    pub fn determinant(&self) -> f64 {
        let b = self.cofactors();
        b[0] * b[11] - b[1] * b[10] + b[2] * b[9] + b[3] * b[8] - b[4] * b[7] + b[5] * b[6]
    }

    pub fn invert(&self) -> Option<Matrix> {
        let a = &self.0;
        let b = self.cofactors();
        let det = self.determinant();
        if is_equal(det, 0.0) {
            return None;
        }
        let r = [
            a[5] * b[11] - a[6] * b[10] + a[7] * b[9],
            a[2] * b[10] - a[1] * b[11] - a[3] * b[9],
            a[13] * b[5] - a[14] * b[4] + a[15] * b[3],
            a[10] * b[4] - a[9] * b[5] - a[11] * b[3],
            a[6] * b[8] - a[4] * b[11] - a[7] * b[7],
            a[0] * b[11] - a[2] * b[8] + a[3] * b[7],
            a[14] * b[2] - a[12] * b[5] - a[15] * b[1],
            a[8] * b[5] - a[10] * b[2] + a[11] * b[1],
            a[4] * b[10] - a[5] * b[8] + a[7] * b[6],
            a[1] * b[8] - a[0] * b[10] - a[3] * b[6],
            a[12] * b[4] - a[13] * b[2] + a[15] * b[0],
            a[9] * b[2] - a[8] * b[4] - a[11] * b[0],
            a[5] * b[7] - a[4] * b[9] - a[6] * b[6],
            a[0] * b[9] - a[1] * b[7] + a[2] * b[6],
            a[13] * b[1] - a[12] * b[3] - a[14] * b[0],
            a[8] * b[3] - a[9] * b[1] + a[10] * b[0],
        ];
        Some(Matrix(r.map(|v| v / det)))
    }

    /// `self * other`: applies `self` first, then `other`.
    pub fn multiply(&self, other: &Matrix) -> Matrix {
        let a = &self.0;
        let b = &other.0;
        let mut r = [0.0; 16];
        for row in 0..4 {
            for col in 0..4 {
                r[row * 4 + col] = (0..4).map(|k| a[row * 4 + k] * b[k * 4 + col]).sum();
            }
        }
        Matrix(r)
    }

    pub fn transform_point(&self, p: &Vec3) -> Vec3 {
        let m = &self.0;
        Vec3::new(
            p.x * m[0] + p.y * m[4] + p.z * m[8] + m[12],
            p.x * m[1] + p.y * m[5] + p.z * m[9] + m[13],
            p.x * m[2] + p.y * m[6] + p.z * m[10] + m[14],
        )
    }
}
