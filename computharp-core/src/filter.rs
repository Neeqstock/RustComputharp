/// Exponential moving average filter with decay.
/// Converted from NITHlibrary.Tools.Filters.ValueFilters.DoubleFilterMAexpDecaying.
pub struct DoubleFilterMAexpDecaying {
    alpha: f64,
    value: f64,
    initialized: bool,
}

impl DoubleFilterMAexpDecaying {
    pub fn new(alpha: f64) -> Self {
        Self {
            alpha,
            value: 0.0,
            initialized: false,
        }
    }

    pub fn push(&mut self, sample: f64) {
        if !self.initialized {
            self.value = sample;
            self.initialized = true;
        } else {
            self.value = self.alpha * sample + (1.0 - self.alpha) * self.value;
        }
    }

    pub fn pull(&mut self) -> f64 {
        self.value
    }

    pub fn push_pull(&mut self, sample: f64) -> f64 {
        self.push(sample);
        self.pull()
    }

    pub fn value(&self) -> f64 {
        self.value
    }
}

impl Default for DoubleFilterMAexpDecaying {
    fn default() -> Self {
        Self::new(0.1)
    }
}

/// Linear segment mapper: maps an input range to an output range.
/// Converted from NITHlibrary.Tools.Mappers.SegmentMapper.
pub struct SegmentMapper {
    in_min: f64,
    in_max: f64,
    out_min: f64,
    out_max: f64,
}

impl SegmentMapper {
    pub fn new(in_min: f64, in_max: f64, out_min: f64, out_max: f64) -> Self {
        Self {
            in_min,
            in_max,
            out_min,
            out_max,
        }
    }

    pub fn map(&self, value: f64) -> f64 {
        // Clamp input to range
        let clamped = value.clamp(self.in_min, self.in_max);
        // Linear interpolation
        let t = (clamped - self.in_min) / (self.in_max - self.in_min);
        self.out_min + t * (self.out_max - self.out_min)
    }
}
